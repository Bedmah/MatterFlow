use super::*;
use matterflow::api::CertificateIssue;

impl Lang {
    pub(super) fn certificate_message(self, issue: CertificateIssue, available: bool) -> (&'static str, &'static str) {
        use CertificateIssue::*;
        let t = |a, b| self.t(a, b);
        match issue {
            EmbeddedRoot if available => (
                t("Не хватает корневого сертификата", "Missing root certificate"),
                t("Сертификат сервера проверен с помощью встроенного корня Минцифры РФ.", "The server certificate was verified with the embedded Russian root.")),
            Untrusted | EmbeddedRoot => (
                t("Нет доверенной цепочки", "Untrusted certificate chain"),
                t("Попросите ИТ проверить цепочку сервера, HTTPS-прокси и доверенные корни Linux.", "Ask IT to check the server and HTTPS proxy chains and Linux trust settings.")),
            Name => (
                t("Имя в сертификате не совпадает", "Certificate name mismatch"),
                t("Проверьте адрес сервера и настройки HTTPS-прокси.", "Check the server address and HTTPS proxy settings.")),
            Validity => (
                t("Сертификат вне срока действия", "Certificate outside its validity period"),
                t("Проверьте дату и время Linux. Если они верны, обратитесь к администратору.", "Check the Linux clock. If it is correct, contact your administrator.")),
            Purpose => (
                t("Неверное назначение сертификата", "Wrong certificate purpose"),
                t("Сертификат не подходит для подтверждения подлинности сервера. Обратитесь в ИТ.", "The certificate is not valid for server authentication. Contact IT.")),
            Blocked => (
                t("Сертификат отозван", "Certificate revoked"),
                t("Обратитесь в ИТ для замены сертификата.", "Contact IT to replace the certificate.")),
            Invalid => (
                t("Сертификат не прошёл проверку", "Certificate validation failed"),
                t("Попросите ИТ проверить сертификаты сервера и HTTPS-прокси, формат и срок действия списка отзыва.", "Ask IT to check server and HTTPS proxy certificates, CRL format and expiry.")),
        }
    }
}

fn trust_option(
    ui: &mut Ui,
    l: Lang,
    enabled: &mut bool,
    base: Option<&str>,
    issue: Option<CertificateIssue>,
) -> bool {
    use CertificateIssue::*;
    let t = |a, b| l.t(a, b);
    let policy = matterflow::policy::Policy::read();
    let allowed = policy.embedded_root && base.is_none_or(|url| policy.allows(url));
    let available = allowed && base.is_some_and(matterflow::api::embedded_route);
    let mut value = *enabled && available;
    let verified = issue == Some(EmbeddedRoot) && available;
    Frame::NONE.fill(surface_color()).corner_radius(12).inner_margin(Margin::symmetric(12,9)).show(ui,|ui|{
        ui.set_width(ui.available_width());
        if let Some(issue)=issue {
            let (head,description) = l.certificate_message(issue, available);
            ui.label(title(head,16.).color(if verified{acc_color()}else{bad_color()}));
            ui.label(RichText::new(description).size(14.).color(txt_color()));
            ui.add_space(2.);
            ui.separator();
        }
        let switch=ui.add_enabled_ui(available,|ui|kit::wrapped_toggle(ui,&mut value,t("Сертификат Минцифры РФ · Автоматически","Russian Trusted Root CA · Automatic"))).inner;
        if switch.changed(){*enabled=value;}
        ui.label(small(if !allowed {t("Функция отключена администратором.","Disabled by your administrator.")}
            else if base.is_none() {t("Укажите адрес HTTPS.","Enter an HTTPS address.")}
            else if !available {t("При таком прокси используется только доверие Linux.","This proxy route uses Linux trust settings only.")}
            else if !value {t("Проверяем сертификат только по хранилищу Linux.","Only the Linux certificate store will be used.")}
            else {t("Сначала Linux. Если цепочка неполная, проверим её со встроенными сертификатами только для этого аккаунта и сервера.","Linux first. If the chain is incomplete, try bundled certificates for this account and server only.")}));
        let file = std::env::var_os("SSL_CERT_FILE");
        let dirs = std::env::var_os("SSL_CERT_DIR");
        if file.is_some() || dirs.is_some() {
            let names = match (&file, &dirs) {
                (Some(_), Some(_)) => "SSL_CERT_FILE + SSL_CERT_DIR",
                (Some(_), _) => "SSL_CERT_FILE",
                _ => "SSL_CERT_DIR",
            };
            ui.label(small(format!("{} · {names}", t("Источники Linux", "Linux trust sources"))));
            if issue.is_some() {
                if let Some(file) = file && !std::fs::metadata(file).is_ok_and(|m| m.is_file() && m.len() > 0) {
                    ui.label(small(t("SSL_CERT_FILE пуст или недоступен.", "SSL_CERT_FILE is empty or inaccessible.")).color(bad_color()));
                }
                if let Some(dirs) = dirs && !std::env::split_paths(&dirs).any(|p|
                    std::fs::read_dir(p).is_ok_and(|mut d| d.any(|e| e.is_ok()))) {
                    ui.label(small(t("Каталоги SSL_CERT_DIR пусты или недоступны.", "SSL_CERT_DIR directories are empty or inaccessible.")).color(bad_color()));
                }
            }
        }
    });
    verified
}
fn field(
    ui: &mut Ui,
    label: &str,
    value: &mut String,
    hint: &str,
    secret: bool,
    focus: bool,
) -> bool {
    ui.label(title(label, 14.));
    let r = ui.add_sized(
        [ui.available_width(), 42.],
        TextEdit::singleline(value)
            .hint_text(small(hint))
            .password(secret)
            .font(font(16.))
            .margin(Margin::symmetric(13, 10))
            .char_limit(2048),
    );
    if secret && let Some(mut state) = TextEdit::load_state(ui.ctx(), r.id) {
        state.clear_undoer();
        state.store(ui.ctx(), r.id);
    }
    if focus {
        r.request_focus()
    }
    r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
}
impl App {
    pub(super) fn welcome(&mut self, ctx: &Context) {
        use services::Page;
        let l = self.lang;
        let t = |a, b| l.t(a, b);
        CentralPanel::default()
            .frame(Frame::NONE.fill(bg_color()))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(10.);
                    let lang = ui.add(button(t("EN", "RU")));
                    if lang.clicked() {
                        self.lang.0 = !l.0
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(10.);
                        let gear = tool(
                            ui,
                            "settings-2",
                            t(
                                "Настройки",
                                "Settings",
                            ),
                            34.,
                        );
                        if gear.secondary_clicked()
                            || (gear.has_focus()
                                && ui.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::F10)))
                        {
                            self.desktop.system_menu()
                        }
                        if gear.clicked() {
                            self.dock.select(ctx, &mut self.state, Page::Settings);
                        }
                    });
                });
                ScrollArea::vertical().show(ui, |ui| {
                    ui.add_space(((ui.available_height() - 350.) * 0.42).max(10.));
                    ui.vertical_centered(|ui| {
                        let (logo, _) = ui.allocate_exact_size(Vec2::splat(66.), Sense::hover());
                        self.logo(ui, logo);
                        ui.add_space(10.);
                        ui.label(title("MatterFlow", 28.));
                        let d = &mut self.dock;
                        if d.setup_web {
                            ui.label(title("eXpress",20.));
                            ui.add_space(8.);
                            ui.label(small(t("Сервер организации, логин и пароль укажите на странице входа в eXpress.","Enter your organization’s server and credentials on the eXpress sign-in page.")));
                            ui.add_space(18.);
                            if d.setup_error {
                                ui.colored_label(
                                    bad_color(),
                                    t(
                                        "Не удалось открыть eXpress. Проверьте разрешения организации",
                                        "Cannot open eXpress. Check your organization’s policy",
                                    ),
                                );
                            }
                            if ui
                                .add_sized(
                                    [382., 42.],
                                    primary(t("Подключить eXpress", "Connect eXpress")),
                                )
                                .clicked() || ui.input(|i| i.key_pressed(Key::Enter))
                            {
                                if let Some(url) = express::canonical(if d.lab { express::LAB } else { express::HOME }, d.lab)
                                    && (d.lab || matterflow::policy::Policy::read().allows(&url))
                                {
                                    let page = d.welcome_web(url);
                                    if let Some(p) = page {
                                        if self.state.api.is_none() && !self.state.form.saved {
                                            d.cfg.mm = false;
                                            d.mm_started = false;
                                            self.state.paused = true
                                        }
                                        d.select(ctx, &mut self.state, p);
                                        return;
                                    }
                                }
                                d.setup_error = true;
                            }
                            if ui
                                .add_sized([382., 34.], button(t("Назад", "Back")))
                                .clicked()
                                || ui.input(|i| i.key_pressed(Key::Escape))
                            {
                                d.setup_web = false;
                                d.setup_error = false;
                            }
                        } else {
                            ui.label(small(t(
                                "Выберите сервис. Второй можно добавить позже.",
                                "Choose a service. You can add the other one later.",
                            )));
                            ui.add_space(23.);
                            for web in [false, true] {
                                let (r, b) =
                                    ui.allocate_exact_size(vec2(396., 73.), Sense::click());
                                let b = b.on_hover_cursor(CursorIcon::PointingHand);
                                ui.painter().rect_filled(
                                    r,
                                    14,
                                    if b.hovered() || b.has_focus() {
                                        selected_color()
                                    } else {
                                        field_color()
                                    },
                                );
                                icons::logo_service(
                                    ui,
                                    r.left_center() + vec2(34., 0.),
                                    web,
                                    false,
                                );
                                let label = if web {
                                    t("Подключить eXpress", "Connect eXpress")
                                } else {
                                    t("Подключить Mattermost", "Connect Mattermost")
                                };
                                let hint = if web {
                                    t(
                                        "Веб-клиент и корпоративный вход",
                                        "Web client and corporate sign-in",
                                    )
                                } else {
                                    t(
                                        "Команды, каналы и личные сообщения",
                                        "Teams, channels and direct messages",
                                    )
                                };
                                text(
                                    ui,
                                    r.left_center() + vec2(66., -11.),
                                    label,
                                    semibold(17.),
                                    txt_color(),
                                );
                                text(
                                    ui,
                                    r.left_center() + vec2(66., 12.),
                                    hint,
                                    font(13.),
                                    dim_color(),
                                );
                                mark(
                                    ui,
                                    r.right_center() - vec2(22., 0.),
                                    "chevron-right",
                                    17.,
                                    acc_color(),
                                );
                                b.widget_info(|| {
                                    WidgetInfo::labeled(WidgetType::Button, true, label)
                                });
                                qa_rect(
                                    ui,
                                    &self.state,
                                    if web { "qa_setup_web" } else { "qa_setup_mm" },
                                    r,
                                );
                                if b.clicked() {
                                    self.focus = true;
                                    if web {
                                        d.setup_web = true
                                    } else {
                                        d.select(ctx, &mut self.state, Page::Mattermost)
                                    }
                                }
                                ui.add_space(6.);
                            }
                        }
                    });
                });
            });
    }
    pub(super) fn auth(&mut self, ctx: &Context) {
        let l = self.lang;

        let s = &self.state;
        let login = s.form.site.is_some();
        let saved = s.form.saved;
        CentralPanel::default()
            .frame(Frame::NONE.fill(bg_color()))
            .show(ctx, |ui| self.auth_content(ctx, ui, l, login, saved));
    }
    fn auth_content(&mut self, ctx: &Context, ui: &mut Ui, l: Lang, login: bool, saved: bool) {
        let t = |a, b| l.t(a, b);
        let bounds = ui.max_rect();
        let certificate = self.state.form.certificate.is_some();
        let compact = bounds.height() < 590. || certificate && bounds.height() < 700.;
        if !compact {
            let logo = place(bounds.left() + 24., bounds.top() + 21., 30., 30.);
            self.logo(ui, logo);
            text(
                ui,
                logo.right_center() + vec2(10., -1.),
                "MatterFlow",
                semibold(18.),
                txt_color(),
            );
        }
        if (!compact || bounds.width() > 550.)
            && ui
                .place(
                    place(bounds.right() - 85., bounds.top() + 19., 60., 32.),
                    button(t("EN", "RU")),
                )
                .clicked()
        {
            self.lang.0 = !l.0
        }
        let footer = bounds.height() > 640.;
        let h = if saved {
            if self.state.form.recovery.is_some() {
                if self.state.form.certificate.is_some() {
                    506.
                } else {
                    420.
                }
            } else {
                260.
            }
        } else if login {
            if self.state.form.mfa || self.state.form.oauth {
                553.
            } else {
                465.
            }
        } else {
            510.
        };
        let top = if compact {
            (bounds.center().y - if certificate { 230. } else { 190. }).max(bounds.top() + 6.)
        } else {
            (bounds.center().y - h * 0.5).max(bounds.top() + 62.)
        };
        let mut content = ui.new_child(UiBuilder::new().max_rect(place(
            bounds.center().x - 182.,
            top,
            364.,
            (bounds.bottom() - top - if footer { 44. } else { 6. }).max(60.),
        )));
        ScrollArea::vertical()
            .id_salt(("form", login, saved, certificate))
            .show(&mut content, |ui| {
                self.form(ctx, ui, l, login, saved, compact)
            });
        if footer {
            ui.painter().text(
                bounds.center_bottom() - vec2(0., 23.),
                Align2::CENTER_CENTER,
                concat!("MatterFlow ", env!("CARGO_PKG_VERSION")),
                font(12.),
                dim_color(),
            );
        }
    }
    fn form(
        &mut self,
        ctx: &Context,
        ui: &mut Ui,
        l: Lang,
        login: bool,
        saved: bool,
        compact: bool,
    ) {
        let t = |a, b| l.t(a, b);
        ui.set_width(364.);
        ui.spacing_mut().item_spacing.y = if compact { 4. } else { 6. };
        ui.vertical_centered(|ui| {
            if !compact {
                let size = if login { 52. } else { 74. };
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
                self.logo(ui, rect);
                ui.add_space(9.);
            }
            ui.label(title(
                if saved {
                    t("Ваша сессия", "Your session")
                } else if login {
                    t("Вход в Mattermost", "Sign in to Mattermost")
                } else {
                    t("Подключить Mattermost", "Connect Mattermost")
                },
                if compact { 20. } else { 25. },
            ));
            if let Some(site) = &self.state.form.site {
                let server = site.base.strip_prefix("https://").unwrap_or(&site.base);
                let subtitle = if site.version.is_empty() {
                    server.to_string()
                } else {
                    format!("{server}  ·  {}", site.version)
                };
                ui.add(Label::new(small(subtitle)).truncate());
            } else if let Some(connection) = &self.state.form.recovery {
                ui.add(Label::new(small(&connection.base)).truncate())
                    .on_hover_text(&connection.base);
            } else if !saved && !compact {
                ui.label(
                    RichText::new(t(
                        "Укажите адрес вашего рабочего пространства",
                        "Enter the address of your workspace",
                    ))
                    .color(dim_color())
                    .size(15.),
                );
            }
        });
        ui.add_space(if compact { 4. } else { 16. });
        // The modal owns keyboard navigation, even before a session is restored.
        let active = !self.state.form.busy && !self.initial_choices();
        let s = &mut self.state;
        let f = &mut s.form;
        let focus = active && self.focus;
        if active {
            self.focus = false
        }
        let mut next = false;
        let mut back = false;
        ui.add_enabled_ui(active, |ui| {
            if saved {
                if active {
                    if f.forget_pending {
                        ui.label(t("Выход не завершён. Автовход заблокирован. Проверьте доступ к связке ключей и повторите удаление.", "Sign-out incomplete. Automatic login is blocked. Unlock the keyring and try again."));
                        back = ui.add_sized([364.,42.],primary(t("Повторить удаление","Retry removal"))).clicked();
                    } else if f.confirm_forget {
                        ui.label(t("Удалить сохранённый вход, черновики и историю загрузок с этого компьютера? Сообщения на сервере останутся.", "Remove saved sign-in, local drafts and download history for this account? Server messages will remain."));
                        back = ui.add_sized([364.,36.],button(t("Удалить с этого компьютера","Remove from this computer"))).clicked();
                        if ui.add_sized([364.,36.],primary(t("Отмена","Cancel"))).clicked() || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                            f.confirm_forget=false;
                        }
                    } else {
                        if let Some(connection)=&mut f.recovery && connection.base.starts_with("https://"){
                            let was_enabled = connection.enabled;
                            trust_option(ui,l,&mut connection.enabled,Some(&connection.base),f.certificate);
                            if was_enabled && !connection.enabled && !s.isolated
                                && let Err(e) = matterflow::vault::restrict_trust(s.slot, &connection.base) {
                                s.error = Some(e);
                            }
                            ui.add_space(5.);
                        }
                        next=ui.add_sized([364.,42.],primary(t("Повторить подключение","Retry connection"))).clicked();
                        if s.error==Some(Error::Vault) && ui.add_sized([364., 32.],button(t("Войти без сохранения","Sign in once"))).clicked(){
                            *f=crate::controller::Form{temporary:true,..Default::default()};
                            s.error=None;
                            self.focus=true;
                        }
                        let forget = t("Забыть сохранённую сессию", "Forget saved session");
                        if ui.add_sized([364., 32.], button(forget)).clicked(){
                            f.confirm_forget=true;
                        }
                    }
                }
            } else if let Some(site) = &f.site {
                if site.public_oauth&&!s.isolated{
 if !site.password_allowed{f.oauth=true}
 ui.horizontal_wrapped(|ui|{
 if site.password_allowed{ui.selectable_value(&mut f.oauth,false,t("Пароль","Password"));}
 if ui.selectable_value(&mut f.oauth,true,"SSO · OAuth 2.0").clicked(){f.password=Default::default();f.code=Default::default();ctx.memory_mut(|m|m.data.clear());}
 });
}
if f.temporary {ui.label(small(t("Временный вход. Сессия и черновики не сохранятся.","One-time login. Session and drafts will not be saved.")));}
if f.oauth&&site.public_oauth&&!s.isolated{
 ui.label(small(t("Нужна действующая регистрация публичного клиента для вашего сервера. Вход откроется в системном браузере.","Requires an existing public client on this server. Sign in using the system browser.")));
 next|=field(ui,t("Идентификатор клиента","Client ID"),&mut f.client_id,"Client ID",false,focus);
 next|=field(ui,t("Адрес возврата","Callback URL"),&mut f.callback,"http://127.0.0.1:18765/complete",false,false);
 if !f.temporary {ui.checkbox(&mut f.remember,t("Запомнить вход","Stay signed in"));}
 let valid=f.client_id.trim().len()==26&&f.callback.trim().starts_with("http://127.0.0.1:");
 next|=ui.add_enabled_ui(valid,|ui|ui.add_sized([364.,42.],primary(t("Войти в браузере","Continue in browser"))).clicked()).inner;
 next&=valid;
}else if site.password_allowed {
                    let who = t("Логин или email", "Username or email");
                    next |= field(
                        ui,
                        who,
                        &mut f.name,
                        t("Имя пользователя", "Username"),
                        false,
                        focus,
                    );
                    next |= field(
                        ui,
                        t("Пароль", "Password"),
                        &mut f.password,
                        "",
                        true,
                        false,
                    );
                    if f.mfa {
                        let label = t("Код подтверждения", "Verification code");
                        next |= field(ui, label, &mut f.code, "000000", true, false);
                    }
                    ui.add_space(2.);
                    ui.horizontal(|ui| {
                        let remember =
                            RichText::new(t("Запомнить вход", "Stay signed in")).size(14.);
                        if !f.temporary {ui.checkbox(&mut f.remember, remember);}
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.add(button(t("Код MFA", "MFA code"))).clicked() {
                                f.mfa = !f.mfa;
                                f.code = Default::default();
                            }
                        });
                    });
                    ui.add_space(4.);
                    let can = !f.name.trim().is_empty() && !f.password.is_empty();
                    let submit = primary(t("Войти", "Sign in"));
                    next |= ui
                        .add_enabled_ui(can, |ui| ui.add_sized([364., 43.], submit).clicked())
                        .inner;
                    next &= can;
                } else {
                    ui.label(t(
                        "Вход по паролю отключён. Используйте официальный клиент для SSO.",
                        "Password sign-in disabled. Use the official client for SSO.",
                    ));
                }
                back = ui
                    .add_sized([364., 32.], button(t("Изменить адрес", "Change address")))
                    .clicked();
            } else {
                let before=f.address.clone();let label = t("Адрес сервера", "Server address");
                next |= field(
                    ui,
                    label,
                    &mut f.address,
                    "https://chat.example.org",
                    false,
                    focus,
                );
                ui.add_space(8.);
                let can = !f.address.trim().is_empty();
                if f.address != before {
                    f.certificate = None;
                    s.error = None;
                }
                let base = f.trust_base();
                if !s.isolated && let Some(base) = &base && let Err(e) = f.load_trust(s.slot, base) {
                    s.error = Some(e);
                }
                let previous = f.automatic_ca(base.as_deref());
                let mut checked = previous;
                trust_option(ui,l,&mut checked,base.as_deref(),f.certificate);
                if checked != previous && let Some(base) = base {
                    if !checked && !s.isolated && !f.temporary
                        && let Err(e) = matterflow::vault::restrict_trust(s.slot, &base) {
                        s.error = Some(e);
                    }
                    f.choose_ca(base, checked);
                }
                ui.add_space(5.);
                let submit = primary(if s.error.is_some(){t("Повторить","Retry")}else{t("Подключить","Connect")});
                next |= ui
                    .add_enabled_ui(can, |ui| ui.add_sized([364., 44.], submit).clicked())
                    .inner;
                next &= can;
                if !compact && s.error.is_none() && !f.busy {
                    ui.add_space(6.);
                    ui.vertical_centered(|ui| {
                        ui.label(small(t(
                            "Вставьте адрес Mattermost вашей организации",
                            "Paste the Mattermost address of your organization",
                        )));
                    });
                }
            }
        });
        if f.busy {
            ui.vertical_centered(|ui| {
                ui.spinner();
            });
        }
        if f.oauth
            && f.busy
            && ui
                .add(button(t("Отменить вход", "Cancel sign-in")))
                .clicked()
        {
            s.cancel_oauth();
            return;
        }
        let f = &mut s.form;
        let error_key = ui.id().with("auth-error-visible");
        let was_error = ui.data_mut(|d| d.remove_temp::<bool>(error_key)).unwrap_or(false);
        if let Some(e) = s.error
            && !(matches!(e, Error::Network | Error::Certificate(_)) && f.certificate.is_some())
        {
            let error = ui.label(RichText::new(l.error(e)).color(bad_color()).size(14.));
            if !was_error {
                error.scroll_to_me(None);
            }
            ui.data_mut(|d| d.insert_temp(error_key, true));
        }
        if s.remote_logout_failed {
            ui.label(small(t("Локальный выход выполнен. Завершите сессию на сервере через настройки безопасности.","Signed out locally. Revoke the session in server security settings.")));
        }
        if active && !saved {
            let escape = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
            if login {
                back |= escape
            } else if self.dock.cfg.native.is_empty()
                && !self.dock.cfg.accounts.iter().any(|a| a.enabled)
                && (ui
                    .add_sized([364., 32.], button(t("Назад", "Back")))
                    .clicked()
                    || escape)
            {
                self.dock.welcome = true;
                self.focus = true;
                s.error = None;
                return;
            }
        }
        if active && next {
            if saved {
                s.retry_restore()
            } else if login {
                s.login()
            } else {
                s.probe();
                self.focus = true
            }
        } else if back {
            if saved {
                s.logout(None)
            } else {
                f.site = None;
                f.verified = None;
                f.password = Default::default();
                f.code = Default::default();
                f.mfa = false;
                f.oauth = false;
                f.client_id.clear();
                f.callback.clear();
                s.error = None;
                ctx.memory_mut(|m| m.data.clear());
                self.focus = true
            }
        }
    }
}
