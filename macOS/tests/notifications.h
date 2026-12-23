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
    if (activeNotice || !checkPresentation(mock, UNNotificationPresentationOptionNone)) return NO;
    UNNotificationRequest *fresh = makeNotice("Test", "Click", 0, 43);
    if (!checkResponse(mock, UNNotificationDefaultActionIdentifier, 0)) return NO;
    mock.accepted = fresh;
    if (!checkResponse(mock, UNNotificationDismissActionIdentifier, 0)) return NO;
    return checkResponse(mock, UNNotificationDefaultActionIdentifier, 43) && !activeNotice;
}
