//! Account-local lookups. A passive check never starts a direct channel.
use super::*;
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    #[default]
    Unknown,
    Found,
    Missing,
    Disabled,
    Failed,
    Checking,
}
#[derive(Default)]
pub struct Directory {
    records: HashMap<String, (Instant, State, Option<String>)>,
    next: Option<Instant>,
    pending: Option<String>,
    pub issue: Option<(String, Instant)>,
}
impl Directory {
    pub fn state(&self, n: &str) -> State {
        if self.pending.as_deref() == Some(n) {
            return State::Checking;
        }
        self.records
            .get(n)
            .filter(|r| r.0 > Instant::now())
            .map_or(State::Unknown, |r| r.1)
    }
}
fn outcome(name: &str, response: &Result<User>) -> State {
    match response {
        Ok(u) if !u.id.is_empty() && u.username.eq_ignore_ascii_case(name) => {
            if !u.contactable() {
                State::Disabled
            } else {
                State::Found
            }
        }
        Err(Error::Missing) => State::Missing,
        _ => State::Failed,
    }
}
impl Controller {
    pub fn jira_batch(&mut self,names:Vec<String>){
        if names.is_empty() || self.running("jira-batch") || !self.chat.online{return}
        let Some(api)=self.api.clone()else{return};
        if let Some(wait)=self.chat.jira_people.next.and_then(|t|t.checked_duration_since(Instant::now())){self.ctx.request_repaint_after(wait);return}
        let epoch=self.serial_session;
        let mut keys=std::collections::BTreeSet::new();
        for n in names{
            if matterflow::directory::valid_login(&n)&&self.chat.jira_people.state(&n)==State::Unknown && n!=self.chat.me.username{keys.insert(n);}
            if keys.len()>=30{break}
        }
        if keys.is_empty(){return}
        let keys=keys.into_iter().collect::<Vec<_>>();
        self.run("jira-batch",async move{
            let result=api.usernames(&keys).await;
            Ok(Reply::JiraBatch(epoch,keys,result))
        });
    }
    pub(super) fn jira_batch_answer(&mut self,epoch:u64,names:Vec<String>,batch:Result<Vec<User>>){
        if self.serial_session!=epoch{return}
        for n in names{
            let result=match &batch{
                Ok(users)=>{
                    let mut found=users.iter().filter(|u|u.username.eq_ignore_ascii_case(&n)&&u.id!=self.chat.me.id);
                    match (found.next(),found.next()){(Some(u),None)=>Ok(u.clone()),(None,_)=>Err(Error::Missing),_=>Err(Error::Protocol)}
                }
                Err(Error::Rate(wait))=>Err(Error::Rate(*wait)),
                _=>Err(Error::Protocol),
            };
            self.jira_answer(n,epoch,false,result);
        }
    }
    pub fn jira_direct(&mut self, name: String) {
        if let Some(u)=self.chat.users.values().find(|u|u.contactable()&&u.id!=self.chat.me.id&&u.username.eq_ignore_ascii_case(&name)).cloned(){self.jira_start(u);return}
        let dir = &mut self.chat.jira_people;
        let state = dir.state(&name);
        if matches!(state, State::Missing | State::Disabled) {
            dir.issue = Some((name, Instant::now()));
            return;
        }
        if state == State::Found
            && let Some(id) = dir.records.get(&name).and_then(|r| r.2.as_ref())
            && let Some(user) = self
                .chat
                .users
                .get(id)
                .filter(|u| u.username.eq_ignore_ascii_case(&name) && u.delete_at == 0)
                .cloned()
        {
            self.jira_start(user);
            return;
        }
        self.jira_request(name, true);
    }
    fn jira_start(&mut self, user: User) {
        if let Some(ch) = self
            .chat
            .channels
            .iter()
            .find(|c| c.peer(&self.chat.me.id) == Some(&user.id))
        {
            let id = ch.id.clone();
            self.dismiss();
            self.open(id)
        } else {
            self.direct(user)
        }
    }
    pub fn jira_request(&mut self, name: String, open: bool) {
        let Some(api) = self.api.clone() else { return };
        if !open && (self.running("jira-check") || self.running("jira-open") || !self.chat.online) {
            return;
        }
        let dir = &mut self.chat.jira_people;
        if !open
            && let Some(wait) = dir
                .next
                .and_then(|t| t.checked_duration_since(Instant::now()))
        {
            self.ctx.request_repaint_after(wait);
            return;
        }
        if open && self.running("jira-check") {
            self.cancel("jira-check");
        }
        let dir = &mut self.chat.jira_people;
        dir.pending = Some(name.clone());
        let epoch = self.serial_session;
        self.run(if open { "jira-open" } else { "jira-check" }, async move {
            let answer = api.username(&name).await;
            Ok(Reply::JiraPerson(name, epoch, open, Box::new(answer)))
        });
    }
    pub(super) fn jira_answer(
        &mut self,
        name: String,
        epoch: u64,
        open: bool,
        response: Result<User>,
    ) {
        if self.serial_session != epoch {
            return;
        }
        let dir = &mut self.chat.jira_people;
        dir.pending = None;
        let state = outcome(&name, &response);
        let delay = match &response {
            Err(Error::Rate(n)) => Duration::from_secs((*n).clamp(2, 3600)),
            _ if state == State::Failed => Duration::from_secs(3),
            _ => Duration::from_millis(450),
        };
        let now = Instant::now();
        dir.next = Some(now + delay);
        let expiry = now + Duration::from_secs(if state == State::Failed { 45 } else { 600 });
        if dir.records.len() >= 4096 {
            dir.records.retain(|_, r| r.0 > now);
            if dir.records.len() >= 4096 {
                dir.records.clear()
            }
        }
        dir.records.insert(
            name.clone(),
            (expiry, state, response.as_ref().ok().map(|u| u.id.clone())),
        );
        if state == State::Found
            && let Ok(u) = response
        {
            self.chat.users.insert(u.id.clone(), u.clone());
            if open {
                self.jira_start(u);
            }
        } else if open {
            dir.issue = Some((name, now));
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batch_confirmation_does_not_create_and_click_opens_existing_dm(){
        let mut c=Controller::new(Default::default(),false);
        c.chat.me.id="self".into();
        let names=vec!["colleague".into(),"notfound".into()];
        let response=vec![User{id:"peer".into(),username:"colleague".into(),..Default::default()}];
        c.jira_batch_answer(c.serial_session+1,names.clone(),Ok(response.clone()));
        assert!(!c.chat.users.contains_key("peer"));
        c.jira_batch_answer(c.serial_session,names,Ok(response));
        assert!(c.chat.channels.is_empty()&&c.chat.current.is_empty());
        assert_eq!(c.chat.jira_people.state("notfound"),State::Missing);
        c.chat.channels.push(matterflow::model::Channel{id:"dialog".into(),kind:"D".into(),name:"peer__self".into(),..Default::default()});
        c.jira_direct("colleague".into());
        assert_eq!(c.chat.current,"dialog");
        assert!(!c.running("panel"));
    }
    #[test]
    fn jira_contact_checks_are_read_only() {
        let mut c = Controller::new(Default::default(), false);
        let epoch = c.serial_session;
        for (answer, state) in [
            (Err(Error::Missing), State::Missing),
            (Err(Error::Forbidden), State::Failed),
            (Err(Error::Network), State::Failed),
            (
                Ok(User {
                    id: "p".into(),
                    username: "user".into(),
                    delete_at: 123,
                    ..Default::default()
                }),
                State::Disabled,
            ),
            (
                Ok(User {
                    id: "p".into(),
                    username: "user".into(),
                    ..Default::default()
                }),
                State::Found,
            ),
        ] {
            c.jira_answer("user".into(), epoch, false, answer);
            assert_eq!(c.chat.jira_people.state("user"), state);
            assert!(!c.running("panel") && c.chat.channels.is_empty());
        }
        c.jira_answer("user".into(), epoch + 1, false, Err(Error::Missing));
        assert_eq!(c.chat.jira_people.state("user"), State::Found);
    }
}
