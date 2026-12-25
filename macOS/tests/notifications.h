// Offline replacement for the two UNUserNotificationCenter callbacks used
// by submitNotice. Never asks for permissions or posts a real alert.
@interface MFMockCenter : NSObject
@property BOOL reject;
@property(copy) NSString *actionIdentifier;
- (id)notification;
@property(strong) UNNotificationRequest *accepted;
@end
@implementation MFMockCenter
- (void)addNotificationRequest:(UNNotificationRequest *)request withCompletionHandler:(void (^)(NSError *))done {
    self.accepted = request;
    done(self.reject ? [NSError errorWithDomain:@"test" code:1 userInfo:nil] : nil);
}
- (void)getDeliveredNotificationsWithCompletionHandler:(void (^)(NSArray *))done {
    done(@[self]);
}
- (UNNotificationRequest *)request { return self.accepted; }
- (id)notification { return self; }
@end

static BOOL waitForResult(int token, int expected) {
    NSDate *deadline = [NSDate dateWithTimeIntervalSinceNow:3];
    while (mf_notice_state(token) != expected && deadline.timeIntervalSinceNow > 0)
        [NSRunLoop.mainRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.02]];
    return mf_notice_state(token) == expected;
}
static BOOL checkPresentation(MFMockCenter *mock, UNNotificationPresentationOptions expected) {
    __block BOOL done = NO;
    __block BOOL correct = NO;
    [events userNotificationCenter:(id)mock willPresentNotification:(id)mock
             withCompletionHandler:^(UNNotificationPresentationOptions value) {
        correct = value == expected;
        done = YES;
    }];
    NSDate *deadline = [NSDate dateWithTimeIntervalSinceNow:2];
    while (!done && deadline.timeIntervalSinceNow > 0)
        [NSRunLoop.mainRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.02]];
    return done && correct;
}

static BOOL checkResponse(MFMockCenter *mock, NSString *kind, int expected) {
    __block BOOL done = NO;
    mock.actionIdentifier = kind;
    [events userNotificationCenter:(id)mock didReceiveNotificationResponse:(id)mock
             withCompletionHandler:^{ done = YES; }];
    NSDate *deadline = [NSDate dateWithTimeIntervalSinceNow:2];
    while (!done && deadline.timeIntervalSinceNow > 0)
        [NSRunLoop.mainRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.02]];
    return done && mf_poll() == expected;
}

static BOOL checkNotifications(void) {
    if (noticePhoto(NULL, 1, 1) || noticePhoto((const uint8_t *)"bad", 4096, 1)) return NO;
    const uint8_t pixels[16] = {255,0,0,255,0,255,0,255,0,0,255,255,255,255,255,255};
    NSURL *file = noticePhoto(pixels, 2, 2);
    if (!file) return NO;
    UNNotificationAttachment *photo = [UNNotificationAttachment attachmentWithIdentifier:@"sender" URL:file options:nil error:nil];
    [NSFileManager.defaultManager removeItemAtURL:file error:nil];
    if (!photo) return NO;
    if (!(notificationOptions & UNAuthorizationOptionBadge)) return NO;
    status = [[NSStatusBar systemStatusBar] statusItemWithLength:NSVariableStatusItemLength];
    mf_badge(-1, 3);
    if (![status.button.title isEqualToString:@"3"]) return NO;
    if (![NSApp.dockTile.badgeLabel isEqualToString:@"•"]) return NO;
    mf_badge(7, -1);
    if (![NSApp.dockTile.badgeLabel isEqualToString:@"7"]) return NO;
    if (![status.button.title isEqualToString:@" •"]) return NO;
    NSApp.dockTile.badgeLabel = nil;
    status.button.title = @"";
    restoreBadges();
    if (![NSApp.dockTile.badgeLabel isEqualToString:@"7"] || ![status.button.title isEqualToString:@" •"]) return NO;
    mf_badge(7, 0);
    if (![NSApp.dockTile.badgeLabel isEqualToString:@"7"] || status.button.title.length) return NO;
    mf_badge(0, 12);
    if (NSApp.dockTile.badgeLabel.length || ![status.button.title isEqualToString:@"12"]) return NO;
    mf_badge(0, 0);
    if (status.button.title.length) return NO;
    [NSStatusBar.systemStatusBar removeStatusItem:status];
    if (NSApp.dockTile.badgeLabel.length) return NO;
    MFMockCenter *mock = [MFMockCenter new];
    UNUserNotificationCenter *center = (id)mock;
    UNNotificationRequest *silent = makeNotice("Test","Silent",2,41);
    if (silent.content.sound || mf_notice_state(41) != NoticeWaiting) return NO;
    UNNotificationPresentationOptions visible = UNNotificationPresentationOptionBanner |
                                                 UNNotificationPresentationOptionList;
    mock.accepted = silent;
    if (!checkPresentation(mock, visible)) return NO;
    mock.reject = YES;
    submitNotice(center, silent);
    if (!waitForResult(41, NoticeFailed)) return NO;
    UNNotificationRequest *chime = makeNotice("Test","Chime",1,42);
    if (!chime.content.sound || [silent.identifier isEqualToString:chime.identifier]) return NO;
    mock.reject = NO;
    mock.accepted = nil;
    submitNotice(center, silent);
    if (mock.accepted != nil || mf_notice_state(42) != NoticeWaiting) return NO;
    submitNotice(center, chime);
    if (!waitForResult(42, NoticeAccepted) || !waitForResult(42, NoticeDelivered)) return NO;
    if (!checkPresentation(mock, visible | UNNotificationPresentationOptionSound)) return NO;
    mf_dismiss(42);
    if (identifiers[@42] || !checkPresentation(mock, UNNotificationPresentationOptionNone)) return NO;
    UNNotificationRequest *fresh = makeNotice("Test", "Click", 0, 43);
    if (!checkResponse(mock, UNNotificationDefaultActionIdentifier, 0)) return NO;
    UNNotificationRequest *second = makeNotice("Test", "Other chat", 2, 44);
    mock.accepted = second;
    if (!checkResponse(mock, UNNotificationDefaultActionIdentifier, 44) || !identifiers[@43]) return NO;
    mock.accepted = makeNotice("Test","Read",2,45);
    if (!checkResponse(mock, @"read-chat", 45) || !mf_read_action()) return NO;
    mock.accepted = fresh;
    if (!checkResponse(mock, UNNotificationDismissActionIdentifier, 0)) return NO;
    if (!checkResponse(mock, UNNotificationDefaultActionIdentifier, 43) || identifiers[@43]) return NO;
    responses = [NSMutableArray new];
    UNMutableNotificationContent *old = [UNMutableNotificationContent new];
    old.userInfo = @{@"route":@"first"};
    mock.accepted = [UNNotificationRequest requestWithIdentifier:@"previous" content:old trigger:nil];
    if (!checkResponse(mock, UNNotificationDefaultActionIdentifier, 0)) return NO;
    old.userInfo = @{@"route":@"second"};
    mock.accepted = [UNNotificationRequest requestWithIdentifier:@"other" content:old trigger:nil];
    if (!checkResponse(mock, @"read-chat", 0)) return NO;
    char buf[64];
    if (mf_prior(buf,sizeof(buf))!=1 || strcmp(buf,"first")) return NO;
    if (mf_prior(buf,sizeof(buf))!=2 || strcmp(buf,"second")) return NO;
    return !mf_prior(buf,sizeof(buf));
}
