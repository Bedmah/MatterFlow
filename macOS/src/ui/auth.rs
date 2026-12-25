use super::*;
use matterflow::api::CertificateIssue;

fn trust_option(
    ui: &mut Ui,
    l: Lang,
    enabled: &mut bool,
    https: bool,
    issue: Option<CertificateIssue>,
) -> bool {
    use CertificateIssue::*;
    let t = |a, b| l.t(a, b);
    let allowed = matterflow::policy::Policy::read().embedded_root;
    let available = https && allowed;
    let mut value = *enabled && available;
    let verified = issue == Some(EmbeddedRoot) && available;
    Frame::NONE.fill(surface_color()).corner_radius(12).inner_margin(Margin::symmetric(12, 8)).show(ui,|ui|{
        ui.set_width(ui.available_width());
        if let Some(issue)=issue {
            let (head,description)=match issue {
                EmbeddedRoot if available=>(
                    t("Не хватает корневого сертификата","Missing root certificate"),
                    t("Сертификат сервера проверен с помощью встроенного корня Минцифры РФ.","The server certificate was verified with the embedded Russian root.")),
                Untrusted|EmbeddedRoot=>(
                    t("Нет доверенной цепочки","Untrusted certificate chain"),
                    t("Проверить цепочку сервера не удалось. Уточните сертификаты у администратора.","Ask your administrator to check the server certificate chain.")),
                Name=>(t("Имя сервера не совпадает","Server name mismatch"),
                    t("Сертификат выдан для другого адреса. Проверьте адрес сервера и VPN.","The certificate belongs to a different address. Check the server and VPN.")),
                Validity=>(t("Сертификат вне срока действия","Certificate outside its validity period"),
                    t(desktop_text!("Проверьте дату и время Windows. Если они верны, обратитесь к администратору.","Проверьте дату и время macOS. Если они верны, обратитесь к администратору."),desktop_text!("Check the Windows clock. If it is correct, contact your administrator.","Check the macOS clock. If it is correct, contact your administrator."))),
                Blocked=>(t("Сертификат заблокирован","Certificate blocked"),
                    t("Сертификат отозван или запрещён политикой доверия. Обратитесь к администратору.","The certificate was revoked or blocked by policy. Contact your administrator.")),
            };
            ui.label(title(head,16.).color(if verified{acc_color()}else{bad_color()}));
            ui.label(RichText::new(description).size(14.).color(txt_color()));
            ui.add_space(2.);
            ui.separator();
        }
        let switch=ui.add_enabled_ui(available,|ui|kit::wrapped_toggle(ui,&mut value,t("Сертификаты Минцифры РФ","Russian Trusted CA certificates"))).inner;
        if switch.changed(){*enabled=value;}
        ui.label(small(if !allowed {t("Функция отключена администратором.","Disabled by your administrator.")}
            else if !https {t("Доступно для адресов HTTPS", "Available for HTTPS addresses")}
            else if !value {t(desktop_text!("Только доверенные сертификаты Windows","Только доверенные сертификаты macOS"),desktop_text!("Use Windows trust only","Use macOS trust only"))}
            else {t(desktop_text!("Сначала Windows. При отсутствии корня — только для этого сервера и аккаунта.","Сначала проверяет macOS. Если нужно, клиент дополнит цепочку для этого сервера и аккаунта."),desktop_text!("Windows first. Only for this account and server if the root is missing.","macOS checks first. The client can complete the chain for this server and account."))}));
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
            .margin(Margin::symmetric(12, 10))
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
                                desktop_text!("Настройки · ПКМ для меню трея","Настройки · правый щелчок для меню"),
                                desktop_text!("Settings · Right click for tray menu","Settings · Right click for menu"),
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
                        if let Some(address) = &mut d.setup_url {
                            ui.label(small(t(
                                "Вставьте адрес веб-клиента eXpress вашей организации",
                                "Paste the web address of your eXpress site",
                            )));
                            ui.add_space(18.);
                            let edit = ui.add_sized(
                                [382., 44.],
                                TextEdit::singleline(address)
                                    .hint_text(RichText::new("https://chat.example.org").color(dim_color()))
                                    .margin(11)
                                    .char_limit(2048),
                            );
                            if self.focus {
                                edit.request_focus();
                                self.focus = false
                            }
                            let accept =
                                edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                            if edit.changed() {
                                d.setup_error = false
                            }
                            if d.setup_error {
                                ui.colored_label(
                                    bad_color(),
                                    t(
                                        "Проверьте HTTPS-адрес и разрешения организации",
                                        "Check the HTTPS address and organization policy",
                                    ),
                                );
                            }
                            if ui
                                .add_sized(
                                    [382., 44.],
                                    primary(t("Подключить eXpress", "Connect eXpress")),
                                )
                                .clicked()
                                || accept
                            {
                                if let Some(url) = express::canonical(address, d.lab)
                                    && (d.lab || matterflow::policy::Policy::read().allows(&url))
                                {
                                    let page = if let Some(a) = d.cfg.accounts.first_mut() {
                                        a.url = url;
                                        Some(a.id)
                                    } else {
                                        let mut a = services::Account::fresh(d.lab);
                                        a.url = url;
                                        d.add(a)
                                    };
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
                                .add_sized([382., 32.], button(t("Назад", "Back")))
                                .clicked()
                                || ui.input(|i| i.key_pressed(Key::Escape))
                            {
                                d.setup_url = None;
                                d.setup_error = false;
                            }
                        } else {
                            ui.label(small(t(
                                "Выберите сервис. Второй можно добавить позже.",
                                "Choose a service. You can add the other one later.",
                            )));
                            ui.add_space(24.);
                            for web in [false, true] {
                                let (r, b) =
                                    ui.allocate_exact_size(vec2(396., 72.), Sense::click());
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
                                kit::focus_ring(ui, &b, r, 14);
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
                                        d.setup_url = Some(d.cfg.accounts.first().map_or_else(
                                            || express::HOME.into(),
                                            |a| a.url.clone(),
                                        ))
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
        let compact = saved && self.state.form.recovery.is_some() && bounds.height() < 590.;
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
            if self.state.form.certificate.is_some() {
                510.
            } else {
                415.
            }
        };
        let top = if compact {
            (bounds.center().y - 187.).max(bounds.top() + 6.)
        } else {
            (bounds.center().y - h * 0.5).max(bounds.top() + 62.)
        };
        let mut content = ui.new_child(UiBuilder::new().max_rect(place(
            bounds.center().x - 182.,
            top,
            364.,
            (bounds.bottom() - top - if compact { 4. } else { 16. }).max(60.),
        )));
        ScrollArea::vertical()
            .id_salt(("form", login, saved))
            .show(&mut content, |ui| {
                self.form(ctx, ui, l, login, saved, compact)
            });
        if bounds.height() > 640. {
            ui.painter().text(
                bounds.center_bottom() - vec2(0., 23.),
                Align2::CENTER_CENTER,
                concat!("MatterFlow ", env!("MF_VERSION")),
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
                ui.add_space(8.);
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
            } else if !saved {
                ui.label(
                    RichText::new(t(
                        "Можно ввести адрес без https://",
                        "You can leave out https://",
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
        if let Some(connection)=&mut f.recovery && connection.base.starts_with("https://"){
 trust_option(ui,l,&mut connection.enabled,true,f.certificate);ui.add_space(5.);
 }
 next=ui.add_sized([364.,44.],primary(t("Повторить подключение","Retry connection"))).clicked();
 let forget = t("Забыть сохранённую сессию", "Forget saved session");
                    back = ui.add_sized([364., 32.], button(forget)).clicked();
                }
            } else if let Some(site) = &f.site {
                if site.public_oauth&&!s.isolated{
 if !site.password_allowed{f.oauth=true}
 ui.horizontal_wrapped(|ui|{
 if site.password_allowed{ui.selectable_value(&mut f.oauth,false,t("Пароль","Password"));}
 if ui.selectable_value(&mut f.oauth,true,"SSO · OAuth 2.0").clicked(){f.password=Default::default();f.code=Default::default();ctx.memory_mut(|m|m.data.clear());}
 });
}
if f.oauth&&site.public_oauth&&!s.isolated{
 ui.label(small(t("Нужна действующая регистрация публичного клиента для вашего сервера. Вход откроется в системном браузере.","Requires an existing public client on this server. Sign in using the system browser.")));
 next|=field(ui,t("Идентификатор клиента","Client ID"),&mut f.client_id,"Client ID",false,focus);
 next|=field(ui,t("Адрес возврата","Callback URL"),&mut f.callback,"http://127.0.0.1:18765/complete",false,false);
 ui.checkbox(&mut f.remember,t("Запомнить вход","Stay signed in"));
 let valid=f.client_id.trim().len()==26&&f.callback.trim().starts_with("http://127.0.0.1:");
 next|=ui.add_enabled_ui(valid,|ui|ui.add_sized([364.,44.],primary(t("Войти в браузере","Continue in browser"))).clicked()).inner;
 next&=valid;
}else if site.password_allowed {
                    let who = t("Логин или email", "Username or email");
                    next |= field(
                        ui,
                        who,
                        &mut f.name,
                        "name@example.org",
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
                        ui.checkbox(&mut f.remember, remember);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let action = if f.mfa {
                                t("Убрать поле MFA", "Remove MFA field")
                            } else {
                                t("Ввести код MFA", "Enter MFA code")
                            };
                            if ui.add(button(action)).clicked() {
                                f.mfa = !f.mfa;
                                f.code = Default::default();
                            }
                        });
                    });
                    ui.add_space(4.);
                    let can = !f.name.trim().is_empty() && !f.password.is_empty();
                    let submit = primary(t("Войти", "Sign in"));
                    next |= ui
                        .add_enabled_ui(can, |ui| ui.add_sized([364., 44.], submit).clicked())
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
                if f.address != before { f.system_only_for = None; f.certificate = None; }
                let origin = matterflow::api::normalize(&f.address).ok().filter(|v|v.starts_with("https://"));
                let mut checked = f.system_only_for != origin;
                trust_option(ui,l,&mut checked,origin.is_some(),f.certificate);
                f.system_only_for=origin.filter(|_|!checked);
                ui.add_space(5.);
                let submit = primary(if s.error.is_some(){t("Повторить","Retry")}else{t("Подключить","Connect")});
                next |= ui
                    .add_enabled_ui(can, |ui| ui.add_sized([364., 44.], submit).clicked())
                    .inner;
                next &= can;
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
        if let Some(e) = s.error
            && !(e == Error::Network && f.certificate.is_some())
        {
            ui.label(RichText::new(l.error(e)).color(bad_color()).size(14.));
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
