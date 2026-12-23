#import "native.m"
#import "notifications.h"
bool mf_save_promised(const void *p, size_t n, const char *s) { return false; }
void mf_drop_promise(const void *p) {}
bool mf_read(const void *p, uint64_t n, void *b, size_t l) { return false; }
void mf_release(const void *p) {}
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
        int r[4] = {0};
        bool max = false;
        mf_web_show(p, (__bridge void *)host.contentView, 80, true, false, 100, "QA", r, &max);
        [web.view
            loadHTMLString:
                @"<html><body>Offline "
                @"test<script>window.postMessage({type:'login'},location.origin);window.postMessage({type:'"
                @"unreadChatsCounter',payload:{counter:7}},location.origin);Notification.requestPermission()."
                @"then(x=>new Notification('Test',{body:'Offline only'}));</script></body></html>"
                   baseURL:[NSURL URLWithString:@"https://local.invalid/"]];
        NSDate *end = [NSDate dateWithTimeIntervalSinceNow:8];
        BOOL login = NO, count = NO, notice = NO;
        while (end.timeIntervalSinceNow > 0) {
            [NSRunLoop.mainRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.03]];
            char buf[16384];
            while (mf_web_event(p, buf, sizeof(buf))) {
                puts(buf);
                if (!strcmp(buf, "ask:0"))
                    mf_web_permission(p, 0, 1);
                if (!strcmp(buf, "mf:login"))
                    login = YES;
                if (!strcmp(buf, "mf:unread:7"))
                    count = YES;
                if (!strncmp(buf, "notice:", 7))
                    notice = YES;
            }
            if (login && count && notice)
                break;
        }
        mf_web_close(p);
        if (@available(macOS 14, *)) {
            [WKWebsiteDataStore removeDataStoreForIdentifier:[[NSUUID alloc] initWithUUIDBytes:uid]
                                           completionHandler:^(NSError *err){
                                           }];
        }
        return login && count && notice ? 0 : 1;
    }
}
