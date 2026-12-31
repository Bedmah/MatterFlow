#import "native.m"
#import "notifications.h"
bool mf_save_promised(const void *p, size_t n, const char *s) { return false; }
void mf_drop_promise(const void *p) {}
bool mf_read(const void *p, uint64_t n, void *b, size_t l) { return false; }
void mf_release(const void *p) {}
static BOOL waitForEvent(MFWeb *web, NSString *event) {
    NSDate *deadline = [NSDate dateWithTimeIntervalSinceNow:3];
    while (![web.messages containsObject:event] && deadline.timeIntervalSinceNow > 0) {
        [NSRunLoop.mainRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:.02]];
    }
    return [web.messages containsObject:event];
}
static BOOL checkRoutesAndClose(MFWeb *web) {
    for (NSArray *pair in @[
        @[@"location.hash='#/login'", @"mf:login-required"],
        @[@"location.hash='#/logout'", @"mf:logout"],
        @[@"history.pushState({},'', '/login')", @"mf:login-required"],
        @[@"history.replaceState({},'', '/session-expired')", @"mf:logout"]
    ]) {
        [web.messages removeAllObjects];
        [web.view evaluateJavaScript:pair[0] completionHandler:nil];
        if (!waitForEvent(web, pair[1])) {
            NSLog(@"Expected %@ after %@, got %@", pair[1], pair[0], web.messages);
            return NO;
        }
        NSLog(@"%@ -> %@", pair[0], pair[1]);
    }
    [web.messages removeAllObjects];
    [web.view evaluateJavaScript:@"(()=>{const n=new Notification('Offline'); n.close(); n.close()})()" completionHandler:nil];
    NSDate *end = [NSDate dateWithTimeIntervalSinceNow:3];
    while (end.timeIntervalSinceNow > 0) {
        [NSRunLoop.mainRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:.03]];
        for (NSString *msg in web.messages) {
            if ([msg hasPrefix:@"mf:close:"] && msg.length > 9) {
                for (NSString *event in web.messages) {
                    if (![event hasPrefix:@"notice:"]) continue;
                    NSData *bytes = [[event substringFromIndex:7] dataUsingEncoding:NSUTF8StringEncoding];
                    NSString *token = [NSJSONSerialization JSONObjectWithData:bytes options:0 error:nil][@"id"];
                    if ([[msg substringFromIndex:9] isEqual:token]) {
                        NSLog(@"Close trace %@|%@", event, msg);
                        return YES;
                    }
                }
            }
        }
    }
    return NO;
}

static NSString *noticeID(const char *msg) {
    NSData *data = [str(msg + 7) dataUsingEncoding:NSUTF8StringEncoding];
    id value = [NSJSONSerialization JSONObjectWithData:data options:0 error:nil][@"id"];
    return [value isKindOfClass:NSString.class] ? value : nil;
}
static BOOL checkReload(void *ptr, NSString *oldID) {
    MFWeb *web = (__bridge MFWeb *)ptr;
    [web.view loadHTMLString:
        @"<script>Notification.requestPermission().then(()=>{"
         "const n=new Notification('Second');"
         "n.onclick=()=>window.webkit.messageHandlers.mf.postMessage('mf:hit');"
         "const click=window.mfClick;window.mfClick=k=>{click(k);"
         "window.webkit.messageHandlers.mf.postMessage('mf:done')};});</script>"
        baseURL:[NSURL URLWithString:@"https://local.invalid/"]];
    NSDate *deadline = [NSDate dateWithTimeIntervalSinceNow:5];
    NSString *current = nil;
    int hits = 0, calls = 0;
    while (deadline.timeIntervalSinceNow > 0) {
        [NSRunLoop.mainRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.03]];
        char buf[16384];
        while (mf_web_event(ptr, buf, sizeof(buf))) {
            if (!strcmp(buf, "ask:0")) return NO;
            if (!strncmp(buf, "notice:", 7)) {
                current = noticeID(buf);
                if (!current.length || [current isEqual:oldID]) return NO;
                mf_web_click(ptr, oldID.UTF8String);
            } else if (!strcmp(buf, "mf:hit")) {
                hits++;
            } else if (!strcmp(buf, "mf:done")) {
                if (++calls == 2) return hits == 1;
                if (hits || !current) return NO;
                mf_web_click(ptr, current.UTF8String);
            }
        }
    }
    return NO;
}
static BOOL checkWindow(NSWindow *host) {
    void *view = (__bridge void *)host.contentView;
    int saved[] = {50000, 50000, 9000, 9000};
    float legacy[] = {80, 40, 1040, 710};
    mf_restore_window(view, saved, legacy);
    if (!NSContainsRect(host.screen.visibleFrame, host.frame)) return NO;
    mf_restore_window(view, NULL, legacy);
    int before[4], after[4];
    if (!mf_window_frame(view, before)) return NO;
    for (int i = 0; i < 3; ++i) {
        mf_restore_window(view, before, legacy);
        if (!mf_window_frame(view, after) || memcmp(before, after, sizeof(before))) return NO;
    }
    return YES;
}
@interface TestCaptureFrame : NSObject
@end
@implementation TestCaptureFrame
- (BOOL)isMainFrame { return YES; }
- (NSURLRequest *)request {
    return [NSURLRequest requestWithURL:[NSURL URLWithString:@"https://local.invalid/"]];
}
@end

static BOOL checkParallelCapture(void) {
    MFWeb *web = [MFWeb new];
    web.origins = @[@"https://local.invalid"];
    web.messages = [NSMutableArray array];
    web.choices = [@[@-1, @-1, @-1] mutableCopy];
    id frame = [TestCaptureFrame new];
    __block int grants = 0, denials = 0;
    void (^request)(WKMediaCaptureType) = ^(WKMediaCaptureType type) {
        [web webView:(id)web requestMediaCapturePermissionForOrigin:(id)frame initiatedByFrame:frame
            type:type decisionHandler:^(WKPermissionDecision decision) {
                if (decision == WKPermissionDecisionGrant) grants++;
                if (decision == WKPermissionDecisionDeny) denials++;
            }];
    };
    request(WKMediaCaptureTypeCamera);
    request(WKMediaCaptureTypeMicrophone);
    request(WKMediaCaptureTypeCamera);
    if (grants || denials || web.messages.count != 2) return NO;
    mf_web_permission((__bridge void *)web, 2, 0);
    if (grants || denials != 1) return NO;
    mf_web_permission((__bridge void *)web, 1, 1);
    if (grants != 2 || denials != 1) return NO;
    web.choices[1] = @-1;
    request(WKMediaCaptureTypeCamera);
    [web webView:(id)web didCommitNavigation:nil];
    mf_web_permission((__bridge void *)web, 1, 1);
    return grants == 2 && denials == 2 && !web.captures.count;
}

int main(int argc, char **argv) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        // Recreate winit's menu skeleton without touching the user's running app.
        NSMenu *bar = [NSMenu new];
        NSMenu *app = [NSMenu new];
        [app addItemWithTitle:@"About" action:nil keyEquivalent:@""];
        [app addItem:NSMenuItem.separatorItem];
        [bar addItemWithTitle:@"MatterFlow" action:nil keyEquivalent:@""].submenu = app;
        NSApp.mainMenu = bar;
        events = [MFEvents new];
        mf_commands("[]", false);
        mf_commands("[]", true);
        NSMenuItem *settings = [app itemAtIndex:2];
        NSMenu *menu = NSApp.windowsMenu;
        if (app.numberOfItems != 4 || ![settings.keyEquivalent isEqualToString:@","] ||
            settings.tag != -2 || settings.target != events || ![settings.title isEqualToString:@"Settings…"] ||
            settings.action != @selector(menu:) || !menu ||
            ![[menu itemAtIndex:0].keyEquivalent isEqualToString:@"w"] ||
            [menu itemAtIndex:0].action != @selector(performClose:) ||
            ![[menu itemAtIndex:1].keyEquivalent isEqualToString:@"m"] ||
            [menu itemAtIndex:1].action != @selector(performMiniaturize:))
            return 2;
        puts("AppKit menus OK");
        if (!checkParallelCapture()) return 4;
        puts("Concurrent media permission callbacks OK");
        if (!checkNotifications()) return 3;
        puts("Offline notification callbacks OK");
        NSString *script = [NSString stringWithContentsOfFile:@(argv[1])
                                                     encoding:NSUTF8StringEncoding
                                                        error:nil];
        uuid_t uid;
        [NSUUID.UUID getUUIDBytes:uid];
        void *p = mf_web("about:blank", "https://local.invalid", script.UTF8String, uid, false);
        MFWeb *web = (__bridge MFWeb *)p;
        NSWindow *host = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 800, 550)
                                                     styleMask:NSWindowStyleMaskTitled
                                                       backing:NSBackingStoreBuffered
                                                         defer:NO];
        if (!checkWindow(host)) return 4;
        puts("AppKit frame stays on screen after repeated restore");
        int r[4] = {0};
        bool max = false;
        mf_web_show(p, (__bridge void *)host.contentView, 80, true, false, 100, "QA", r, &max);
        [web.view
            loadHTMLString:
                @"<html><body>Offline "
                @"test<script>window.postMessage({type:'appLoaded',payload:false},location.origin);"
                @"window.postMessage({type:'login'},location.origin);window.postMessage({type:'"
                @"unreadChatsCounter',payload:{counter:7}},location.origin);</script></body></html>"
                   baseURL:[NSURL URLWithString:@"https://local.invalid/"]];
        NSDate *end = [NSDate dateWithTimeIntervalSinceNow:8];
        BOOL challenge = NO, logout = NO, login = NO, count = NO, notice = NO;
        NSString *firstID = nil;
        while (end.timeIntervalSinceNow > 0) {
            [NSRunLoop.mainRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.03]];
            char buf[16384];
            while (mf_web_event(p, buf, sizeof(buf))) {
                puts(buf);
                if (!strcmp(buf, "ask:0"))
                    mf_web_permission(p, 0, 1);
                if (!strcmp(buf, "mf:login-required"))
                    challenge = YES;
                if (!strcmp(buf, "mf:logout"))
                    logout = YES;
                if (!strcmp(buf, "mf:login")) {
                    login = YES;
                    // Request permission in the new session, after the login challenge.
                    [web.view evaluateJavaScript:@"Notification.requestPermission().then(x=>{new Notification('Test',{body:'Offline only'});window.postMessage({type:'logout'},location.origin);});void 0" completionHandler:nil];
                }
                if (!strcmp(buf, "mf:unread:7"))
                    count = YES;
                if (!strncmp(buf, "notice:", 7)) {
                    firstID = noticeID(buf);
                    notice = firstID.length > 0;
                }
            }
            if (challenge && login && count && notice && logout)
                break;
        }
        BOOL reload = notice && checkReload(p, firstID);
        if (reload) puts("WebKit permission retained, stale click ignored, new click delivered");
        [web.messages removeAllObjects];
        for (int i = 0; i < 256; ++i) [web push:@"notice:{}"];
        [web push:@"mf:unread:42"];
        BOOL latest = [web.messages.lastObject isEqual:@"mf:unread:42"];
        [web push:@"mf:logout"];
        BOOL retained = web.messages.count == 256 && [web.messages.lastObject isEqual:@"mf:logout"];
        if (retained) puts("Logout retained under notification burst");
        [web.messages removeAllObjects];
        [web push:@"mf:logout"];
        for (int i=0;i<256;i++) [web push:[NSString stringWithFormat:@"mf:close:%d",i]];
        [web push:@"mf:unread:42"];
        BOOL lifecycle = [web.messages containsObject:@"mf:logout"] && web.messages.count == 256;
        if(lifecycle) puts("Logout survived 256 cancellations");
        BOOL routes = reload && checkRoutesAndClose(web);
        [web.messages removeAllObjects];
        [web.view evaluateJavaScript:@"new Notification('A'.repeat(199)+'🚀',{body:'B'.repeat(511)+'🚀',tag:'C'.repeat(199)+'🚀'})" completionHandler:nil];
        BOOL unicode=NO;
        NSDate *deadline = [NSDate dateWithTimeIntervalSinceNow:3];
        while(!unicode && deadline.timeIntervalSinceNow>0) {
            [NSRunLoop.mainRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:.03]];
            for(NSString *event in web.messages) {
                if(![event hasPrefix:@"notice:"]) continue;
                NSData *data=[[event substringFromIndex:7] dataUsingEncoding:NSUTF8StringEncoding];
                NSDictionary *fields=[NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
                unicode=[fields[@"title"] length]==199 && [fields[@"text"] length]==511 && [fields[@"tag"] length]==199;
            }
        }
        if(unicode) puts("No split UTF-16 at notification boundaries");
        if (routes && latest) puts("SPA login, logout, notification close and latest count OK");
        mf_web_close(p);
        if (@available(macOS 14, *)) {
            [WKWebsiteDataStore removeDataStoreForIdentifier:[[NSUUID alloc] initWithUUIDBytes:uid]
                                           completionHandler:^(NSError *err){
                                           }];
        }
        return challenge && login && count && notice && logout && reload && retained && latest && routes && lifecycle && unicode ? 0 : 1;
    }
}
