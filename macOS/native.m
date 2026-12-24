#import <AVFoundation/AVFoundation.h>
#import <Cocoa/Cocoa.h>
#import <CoreImage/CoreImage.h>
#import <ServiceManagement/ServiceManagement.h>
#import <UserNotifications/UserNotifications.h>
#import <WebKit/WebKit.h>

static NSString *str(const char *s) { return [NSString stringWithUTF8String:s] ?: @""; }
static __weak NSWindow *root;
static NSStatusItem *status;
static NSMutableArray<NSString *> *urls;
static int action;
static double pasted;
static NSInteger sequence;
static NSEvent *dragEvent;
static BOOL locked;
static BOOL inactive;
static void activate(NSWindow *w) {
    [NSApp activateIgnoringOtherApps:YES];
    [w deminiaturize:nil];
    [w makeKeyAndOrderFront:nil];
}
// Accessed on the AppKit thread. A token is only valid for the active
// Rust target, and a UUID prevents reusing an old process's notification.
static NSString *activeNotice;
static int noticeToken, noticeState;
enum { NoticeDenied = -2, NoticeFailed = -1, NoticeWaiting, NoticeAccepted, NoticeDelivered };

static void removeNotice(UNUserNotificationCenter *center, NSString *identifier) {
    [center removePendingNotificationRequestsWithIdentifiers:@[identifier]];
    [center removeDeliveredNotificationsWithIdentifiers:@[identifier]];
}

static void checkDelivery(UNUserNotificationCenter *center, NSString *identifier, int tries) {
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC), dispatch_get_main_queue(), ^{
        if (![activeNotice isEqualToString:identifier]) return;
        [center getDeliveredNotificationsWithCompletionHandler:^(NSArray<UNNotification *> *items) {
            BOOL delivered = NO;
            for (UNNotification *item in items) {
                if ([item.request.identifier isEqualToString:identifier]) {
                    delivered = YES;
                    break;
                }
            }
            dispatch_async(dispatch_get_main_queue(), ^{
                if (![activeNotice isEqualToString:identifier]) return;
                if (delivered) noticeState = NoticeDelivered;
                else if (tries > 1) checkDelivery(center, identifier, tries - 1);
            });
        }];
    });
}

static void submitNotice(UNUserNotificationCenter *center, UNNotificationRequest *request) {
    if (![activeNotice isEqualToString:request.identifier]) return;
    __weak UNUserNotificationCenter *weakCenter = center;
    [center addNotificationRequest:request withCompletionHandler:^(NSError *error) {
        for (UNNotificationAttachment *item in request.content.attachments) {
            if ([item.identifier isEqualToString:@"sender"]) [NSFileManager.defaultManager removeItemAtURL:item.URL error:nil];
        }
        UNUserNotificationCenter *center = weakCenter;
        if (!center) return;
        dispatch_async(dispatch_get_main_queue(), ^{
            if (![activeNotice isEqualToString:request.identifier]) {
                removeNotice(center, request.identifier);
                return;
            }
            noticeState = error ? NoticeFailed : NoticeAccepted;
            if (!error) checkDelivery(center, request.identifier, 2);
        });
    }];
}

static UNNotificationRequest *makeNotice(const char *title, const char *body, int sound, int token) {
    activeNotice = NSUUID.UUID.UUIDString;
    noticeToken = token;
    noticeState = NoticeWaiting;
    UNMutableNotificationContent *c = [UNMutableNotificationContent new];
    c.title = str(title);
    c.body = str(body);
    if (sound == 0) c.sound = UNNotificationSound.defaultSound;
    if (sound == 1) c.sound = [UNNotificationSound soundNamed:@"MatterFlow.wav"];
    return [UNNotificationRequest requestWithIdentifier:activeNotice content:c trigger:nil];
}

// AppKit owns notification icons. Supply the sender as an optional preview.
static NSURL *noticePhoto(const uint8_t *pixels, size_t width, size_t height) {
    if (!pixels || !width || !height || width > 2048 || height > 2048) return nil;
    NSBitmapImageRep *image = [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL
        pixelsWide:width pixelsHigh:height bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES
        isPlanar:NO colorSpaceName:NSDeviceRGBColorSpace bytesPerRow:width*4 bitsPerPixel:32];
    if (!image.bitmapData) return nil;
    memcpy(image.bitmapData, pixels, width*height*4);
    NSData *png = [image representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
    NSURL *url = [[NSFileManager.defaultManager.temporaryDirectory URLByAppendingPathComponent:NSUUID.UUID.UUIDString] URLByAppendingPathExtension:@"png"];
    return [png writeToURL:url options:NSDataWritingWithoutOverwriting error:nil] ? url : nil;
}
void mf_notify(const char *title, const char *body, int sound, int token,
               const uint8_t *pixels, size_t width, size_t height) {
    UNNotificationRequest *request = makeNotice(title, body, sound, token);
    if (!NSBundle.mainBundle.bundleIdentifier) {
        noticeState = NoticeFailed;
        return;
    }
    UNUserNotificationCenter *center = UNUserNotificationCenter.currentNotificationCenter;
    NSURL *photo = noticePhoto(pixels, width, height);
    [center requestAuthorizationWithOptions:UNAuthorizationOptionAlert | UNAuthorizationOptionSound
                          completionHandler:^(BOOL granted, NSError *error) {
        dispatch_async(dispatch_get_main_queue(), ^{
            if (![activeNotice isEqualToString:request.identifier] || error || !granted) {
                if (photo) [NSFileManager.defaultManager removeItemAtURL:photo error:nil];
                if ([activeNotice isEqualToString:request.identifier]) noticeState = error ? NoticeFailed : NoticeDenied;
                return;
            }
            UNNotificationAttachment *avatar = photo && !locked && !inactive ?
                [UNNotificationAttachment attachmentWithIdentifier:@"sender" URL:photo options:nil error:nil] : nil;
            if (!avatar) {
                if (photo) [NSFileManager.defaultManager removeItemAtURL:photo error:nil];
                submitNotice(center, request);
                return;
            }
            UNMutableNotificationContent *content = [request.content mutableCopy];
            content.attachments = @[avatar];
            submitNotice(center, [UNNotificationRequest requestWithIdentifier:request.identifier content:content trigger:nil]);
        });
    }];
}
int mf_notice_state(int token) {
    return token == noticeToken ? noticeState : NoticeFailed;
}
void mf_dismiss(int token) {
    if (!activeNotice || token != noticeToken) return;
    NSString *identifier = activeNotice;
    activeNotice = nil;
    if (NSBundle.mainBundle.bundleIdentifier)
        removeNotice(UNUserNotificationCenter.currentNotificationCenter, identifier);
}

// Optional local smoke check. No sign-in, permission prompt, account access,
// notification content logging or changes to the user's sound settings.
int mf_check_notifications(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        if (!NSBundle.mainBundle.bundleIdentifier) return 1;
        UNUserNotificationCenter *center = UNUserNotificationCenter.currentNotificationCenter;
        __block BOOL done = NO;
        __block BOOL sent = NO;
        [center getNotificationSettingsWithCompletionHandler:^(UNNotificationSettings *settings) {
            dispatch_async(dispatch_get_main_queue(), ^{
                printf("authorized=%d undetermined=%d alerts=%d sound=%d badges=%d style=%ld\n",
                       settings.authorizationStatus == UNAuthorizationStatusAuthorized,
                       settings.authorizationStatus == UNAuthorizationStatusNotDetermined,
                       settings.alertSetting == UNNotificationSettingEnabled,
                       settings.soundSetting == UNNotificationSettingEnabled,
                       settings.badgeSetting == UNNotificationSettingEnabled, (long)settings.alertStyle);
                if (settings.authorizationStatus != UNAuthorizationStatusAuthorized) {
                    done = YES;
                    return;
                }
                sent = YES;
                submitNotice(center, makeNotice("MatterFlow", "Проверка уведомлений MatterFlow", 2, 1));
            });
        }];
        NSDate *end = [NSDate dateWithTimeIntervalSinceNow:6];
        while (!done && end.timeIntervalSinceNow > 0) {
            [NSRunLoop.mainRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.05]];
            if (sent && (noticeState < 0 || noticeState == NoticeDelivered)) break;
        }
        printf("submitted=%d accepted=%d delivered=%d\n", sent, noticeState>0, noticeState==NoticeDelivered);
        if (sent) mf_dismiss(1);
        return (sent && noticeState == NoticeDelivered) ? 0 : 1;
    }
}

@interface MFEvents : NSObject <UNUserNotificationCenterDelegate>
@end
@implementation MFEvents
- (void)menu:(NSMenuItem *)item {
    action = (int)item.tag;
    if (action != -3 && action != -4 && action != -6 && action != -7)
        activate(root);
}
- (void)url:(NSAppleEventDescriptor *)event withReplyEvent:(NSAppleEventDescriptor *)reply {
    NSString *s = [event paramDescriptorForKeyword:keyDirectObject].stringValue;
    if (s && s.length <= 8192 && urls.count < 16)
        [urls addObject:s];
}
- (void)userNotificationCenter:(UNUserNotificationCenter *)center
       willPresentNotification:(UNNotification *)note
         withCompletionHandler:(void (^)(UNNotificationPresentationOptions))done {
    dispatch_async(dispatch_get_main_queue(), ^{
        if (![activeNotice isEqualToString:note.request.identifier]) {
            done(UNNotificationPresentationOptionNone);
            return;
        }
        UNNotificationPresentationOptions options = UNNotificationPresentationOptionBanner | UNNotificationPresentationOptionList;
        if (note.request.content.sound) options |= UNNotificationPresentationOptionSound;
        done(options);
    });
}
- (void)userNotificationCenter:(UNUserNotificationCenter *)center
    didReceiveNotificationResponse:(UNNotificationResponse *)response
             withCompletionHandler:(void (^)(void))done {
    dispatch_async(dispatch_get_main_queue(), ^{
      if ([response.actionIdentifier isEqualToString:UNNotificationDefaultActionIdentifier]) {
          if ([activeNotice isEqualToString:response.notification.request.identifier]) {
              action = noticeToken;
              activeNotice = nil;
          }
          activate(root);
      }
      done();
    });
}
@end
static MFEvents *events;
void mf_urls(void) {
    events = [MFEvents new];
    urls = [NSMutableArray new];
    [[NSAppleEventManager sharedAppleEventManager] setEventHandler:events
                                                       andSelector:@selector(url:withReplyEvent:)
                                                     forEventClass:kInternetEventClass
                                                        andEventID:kAEGetURL];
}
bool mf_url(char *buf, size_t size) {
    if (!urls.count)
        return false;
    NSString *s = urls.firstObject;
    [urls removeObjectAtIndex:0];
    return [s getCString:buf maxLength:size encoding:NSUTF8StringEncoding];
}
// Keep winit's application menu and responder chain. The key window can
// also be a detached WebKit window, so window commands have no fixed target.
static void windowMenus(bool english) {
    static NSMenuItem *settings, *windows, *closeItem, *minimize, *zoom;
    NSMenu *bar = NSApp.mainMenu;
    if (!bar.numberOfItems || !events)
        return;
    NSMenu *app = [bar itemAtIndex:0].submenu;
    if (!app)
        return;
    if (!settings) {
        NSInteger index = MIN(1, app.numberOfItems);
        [app insertItem:NSMenuItem.separatorItem atIndex:index];
        settings = [app insertItemWithTitle:@"Settings…" action:@selector(menu:)
                             keyEquivalent:@"," atIndex:index + 1];
        settings.target = events;
        settings.tag = -2;
        windows = [bar addItemWithTitle:@"Window" action:nil keyEquivalent:@""];
        NSMenu *menu = [[NSMenu alloc] initWithTitle:@"Window"];
        windows.submenu = menu;
        closeItem = [menu addItemWithTitle:@"Close" action:@selector(performClose:) keyEquivalent:@"w"];
        minimize = [menu addItemWithTitle:@"Minimize" action:@selector(performMiniaturize:) keyEquivalent:@"m"];
        zoom = [menu addItemWithTitle:@"Zoom" action:@selector(performZoom:) keyEquivalent:@""];
        NSApp.windowsMenu = menu;
    }
    settings.title = english ? @"Settings…" : @"Настройки…";
    windows.title = windows.submenu.title = english ? @"Window" : @"Окно";
    closeItem.title = english ? @"Close" : @"Закрыть";
    minimize.title = english ? @"Minimize" : @"Свернуть";
    zoom.title = english ? @"Zoom" : @"Изменить масштаб окна";
}
void mf_commands(const char *json, bool english) {
    windowMenus(english);
    NSArray *rows = [NSJSONSerialization JSONObjectWithData:[str(json) dataUsingEncoding:NSUTF8StringEncoding]
                                                    options:0
                                                      error:nil];
    NSMenu *menu = [NSMenu new];
    for (NSArray *row in rows) {
        NSMenuItem *item = [menu addItemWithTitle:row[1] action:@selector(menu:) keyEquivalent:@""];
        item.target = events;
        item.tag = [row[0] integerValue];
    }
    status.menu = menu;
}
void mf_attach(void *ptr) {
    root = [(__bridge NSView *)ptr window];
    [NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskLeftMouseDragged | NSEventMaskLeftMouseUp
                                          handler:^NSEvent *(NSEvent *e) {
                                            dragEvent = e.type == NSEventTypeLeftMouseDragged ? e : nil;
                                            return e;
                                          }];
    status = [[NSStatusBar systemStatusBar] statusItemWithLength:NSVariableStatusItemLength];
    NSImage *icon = [NSApp.applicationIconImage copy];
    icon.size = NSMakeSize(18, 18);
    status.button.image = icon;
    [NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskKeyDown
                                          handler:^NSEvent *(NSEvent *e) {
                                            if ((e.modifierFlags &
                                                 (NSEventModifierFlagCommand | NSEventModifierFlagShift |
                                                  NSEventModifierFlagOption)) == NSEventModifierFlagCommand &&
                                                e.keyCode == 9) {
                                                pasted = NSProcessInfo.processInfo.systemUptime;
                                                sequence = NSPasteboard.generalPasteboard.changeCount;
                                            }
                                            return e;
                                          }];
    for (NSString *n in @[ @"com.apple.screenIsLocked", @"com.apple.screenIsUnlocked" ]) {
        [NSDistributedNotificationCenter.defaultCenter addObserverForName:n
                                                                   object:nil
                                                                    queue:NSOperationQueue.mainQueue
                                                               usingBlock:^(NSNotification *note) {
                                                                 locked = [note.name hasSuffix:@"IsLocked"];
                                                               }];
    }
    NSNotificationCenter *workspace = NSWorkspace.sharedWorkspace.notificationCenter;
    for (NSString *name in @[
             NSWorkspaceSessionDidResignActiveNotification, NSWorkspaceSessionDidBecomeActiveNotification,
             NSWorkspaceWillSleepNotification, NSWorkspaceDidWakeNotification
         ]) {
        [workspace addObserverForName:name
                               object:nil
                                queue:NSOperationQueue.mainQueue
                           usingBlock:^(NSNotification *note) {
                             inactive = [note.name isEqual:NSWorkspaceSessionDidResignActiveNotification] ||
                                        [note.name isEqual:NSWorkspaceWillSleepNotification];
                           }];
    }
    if (NSBundle.mainBundle.bundleIdentifier)
        UNUserNotificationCenter.currentNotificationCenter.delegate = events;
}
bool mf_presenting(void) {
    for (NSScreen *screen in NSScreen.screens) {
        CGDirectDisplayID display = [screen.deviceDescription[@"NSScreenNumber"] unsignedIntValue];
        if (CGDisplayIsInMirrorSet(display)) return true;
    }
    NSString *bundle = NSWorkspace.sharedWorkspace.frontmostApplication.bundleIdentifier;
    if (![bundle isEqualToString:@"com.apple.iWork.Keynote"] &&
        ![bundle isEqualToString:@"com.microsoft.Powerpoint"]) return false;
    NSApplicationPresentationOptions opts = NSApp.currentSystemPresentationOptions;
    return (opts & (NSApplicationPresentationFullScreen | NSApplicationPresentationHideMenuBar)) != 0;
}
bool mf_locked(void) { return locked || inactive; }
int mf_poll(void) {
    int a = action;
    action = 0;
    return a;
}
void mf_menu(void) {
    dispatch_async(dispatch_get_main_queue(), ^{
      [status.button performClick:nil];
    });
}
bool mf_open_project(const char *url) {
    NSURL *project = [NSURL URLWithString:[NSString stringWithUTF8String:url]];
    return project && [NSWorkspace.sharedWorkspace openURL:project];
}

void mf_badge(int64_t n, int64_t menu) {
    static int64_t last = INT64_MIN, lastMenu = INT64_MIN;
    if (n == last && menu == lastMenu)
        return;
    last = n;
    NSApp.dockTile.badgeLabel = n < 0 ? @"•" : n > 0 ? @(n).stringValue : nil;
    lastMenu = menu;
    status.button.title = menu < 0 ? @" •" : menu > 0 ? @(menu).stringValue : @"";
}
bool mf_autorun(bool enable) {
    if (@available(macOS 13.0, *)) {
        SMAppService *service = SMAppService.mainAppService;
        return enable ? [service registerAndReturnError:nil] : [service unregisterAndReturnError:nil];
    }
    return false;
}
bool mf_motion(void) { return !NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceMotion; }
uint32_t mf_seq(void) {
    @autoreleasepool {
        return (uint32_t)NSPasteboard.generalPasteboard.changeCount;
    }
}
int mf_kind(void) {
    @autoreleasepool {
        NSArray *types = NSPasteboard.generalPasteboard.types;
        if ([types containsObject:NSPasteboardTypeFileURL])
            return 1;
        if ([types containsObject:NSPasteboardTypeString])
            return 0;
        return ([types containsObject:NSPasteboardTypePNG] || [types containsObject:NSPasteboardTypeTIFF])
                   ? 2
                   : 0;
    }
}
bool mf_paste(bool clear) {
    bool match = pasted > 0 && NSProcessInfo.processInfo.systemUptime - pasted < 0.4 &&
                 sequence == NSPasteboard.generalPasteboard.changeCount;
    if (clear)
        pasted = 0;
    return match;
}
void mf_activate(void *view) { activate([(__bridge NSView *)view window]); }
void *mf_find(const char *title) {
    for (NSWindow *w in NSApp.windows)
        if ([w.title isEqual:str(title)])
            return (__bridge void *)w.contentView;
    return NULL;
}
bool mf_strip(void *view, int height) {
    NSView *v = (__bridge NSView *)view;
    NSPoint pos = [v convertPoint:v.window.mouseLocationOutsideOfEventStream fromView:nil];
    return NSPointInRect(pos, v.bounds) &&
           (v.isFlipped ? pos.y : v.bounds.size.height - pos.y) * v.window.backingScaleFactor < height;
}
bool mf_drag(void *view) {
    NSWindow *w = [(__bridge NSView *)view window];
    if (!w || !(NSEvent.pressedMouseButtons & 1))
        return false;
    [w performWindowDragWithEvent:NSApp.currentEvent];
    return true;
}

// AVFoundation reads ranges through the authenticated Rust buffer. No local HTTP server.
extern bool mf_read(const void *, uint64_t, void *, size_t);
extern void mf_release(const void *);
@interface MFSource : NSObject <AVAssetResourceLoaderDelegate>
@property const void *source;
@property int64_t length;
@property(copy) NSString *uti;
@end
@implementation MFSource
- (void)dealloc {
    mf_release(_source);
}
- (BOOL)resourceLoader:(AVAssetResourceLoader *)loader
    shouldWaitForLoadingOfRequestedResource:(AVAssetResourceLoadingRequest *)request {
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
      [self serve:request];
    });
    return YES;
}
- (void)serve:(AVAssetResourceLoadingRequest *)request {
    AVAssetResourceLoadingContentInformationRequest *info = request.contentInformationRequest;
    info.contentType = _uti;
    info.contentLength = _length;
    info.byteRangeAccessSupported = YES;
    AVAssetResourceLoadingDataRequest *data = request.dataRequest;
    if (data) {
        int64_t off = data.currentOffset;
        int64_t end = data.requestsAllDataToEndOfResource
                          ? _length
                          : MIN(_length, data.requestedOffset + data.requestedLength);
        while (off < end && !request.cancelled) {
            @autoreleasepool {
                size_t len = MIN(131072, end - off);
                NSMutableData *chunk = [NSMutableData dataWithLength:len];
                if (!mf_read(_source, off, chunk.mutableBytes, len)) {
                    [request finishLoadingWithError:[NSError errorWithDomain:NSURLErrorDomain
                                                                        code:NSURLErrorCannotDecodeContentData
                                                                    userInfo:nil]];
                    return;
                }
                if (request.cancelled)
                    return;
                [data respondWithData:chunk];
                off += len;
            }
        }
    }
    if (!request.cancelled)
        [request finishLoading];
}
@end
@interface MFMovie : NSObject
@property(strong) MFSource *source;
@property(strong) AVPlayer *player;
@property(strong) AVPlayerItemVideoOutput *output;
@property(strong) id observer;
@property(atomic) BOOL ended;
@property(atomic) BOOL playing;
@property(atomic) BOOL seeking;
@property(atomic) BOOL preview;
@property double lastResume;
@property(strong) CIContext *ci;
@end
@implementation MFMovie
- (void)dealloc {
    [NSNotificationCenter.defaultCenter removeObserver:_observer];
    [_player pause];
}
@end
void *mf_movie(const void *src, uint64_t size, const char *mime, bool preview) {
    @autoreleasepool {
        MFMovie *m = [MFMovie new];
        m.source = [MFSource new];
        m.source.source = src;
        m.source.length = size;
        m.source.uti =
            [str(mime) containsString:@"quicktime"] ? @"com.apple.quicktime-movie" : @"public.mpeg-4";
        AVURLAsset *asset = [AVURLAsset URLAssetWithURL:[NSURL URLWithString:@"mf-stream://buffer/file.mp4"]
                                                options:nil];
        [asset.resourceLoader
            setDelegate:m.source
                  queue:dispatch_queue_create("io.matterflow.movie", DISPATCH_QUEUE_SERIAL)];
        AVPlayerItem *item = [AVPlayerItem playerItemWithAsset:asset];
        m.output = [[AVPlayerItemVideoOutput alloc] initWithPixelBufferAttributes:@{
            (id)kCVPixelBufferPixelFormatTypeKey : @(kCVPixelFormatType_32BGRA)
        }];
        [item addOutput:m.output];
        m.player = [AVPlayer playerWithPlayerItem:item];
        m.playing = YES;
        m.preview = preview;
        m.player.muted = preview;
        m.player.automaticallyWaitsToMinimizeStalling = NO;
        item.preferredForwardBufferDuration = 0.4;
        m.ci = [CIContext contextWithOptions:nil];
        __weak MFMovie *weak = m;
        m.observer =
            [NSNotificationCenter.defaultCenter addObserverForName:AVPlayerItemDidPlayToEndTimeNotification
                                                            object:item
                                                             queue:nil
                                                        usingBlock:^(NSNotification *note) {
                                                          (void)note;
                                                          weak.playing = NO;
                                                          weak.ended = YES;
                                                        }];
        [m.player play];
        return (__bridge_retained void *)m;
    }
}
void mf_control(void *h, int cmd, double value) {
    @autoreleasepool {
        MFMovie *m = (__bridge MFMovie *)h;
        if (cmd == 0) {
            m.playing = value != 0;
            if (value)
                m.preview = NO;
            if (value)
                [m.player play];
            else
                [m.player pause];
        }
        if (cmd == 1) {
            m.seeking = YES;
            [m.player pause];
            __weak MFMovie *weak = m;
            [m.player seekToTime:CMTimeMakeWithSeconds(value, 600)
                  toleranceBefore:kCMTimeZero
                   toleranceAfter:kCMTimeZero
                completionHandler:^(BOOL finished) {
                  MFMovie *current = weak;
                  if (finished) {
                      current.seeking = NO;
                      if (current.playing)
                          [current.player play];
                  }
                }];
        }
        if (cmd == 2)
            m.player.muted = value != 0;
    }
}
static bool copyImage(CIContext *ctx, CIImage *image, void *buf, int *dims, int limit) {
    if (!image || CGRectIsEmpty(image.extent))
        return false;
    CGFloat scale = MIN(1, limit / MAX(image.extent.size.width, image.extent.size.height));
    image = [image imageByApplyingTransform:CGAffineTransformMakeScale(scale, scale)];
    dims[0] = MIN(limit, (int)image.extent.size.width);
    dims[1] = MIN(limit, (int)image.extent.size.height);
    if (dims[0] <= 0 || dims[1] <= 0)
        return false;
    CGColorSpaceRef space = CGColorSpaceCreateDeviceRGB();
    [ctx render:image
          toBitmap:buf
          rowBytes:dims[0] * 4
            bounds:CGRectMake(image.extent.origin.x, image.extent.origin.y, dims[0], dims[1])
            format:kCIFormatRGBA8
        colorSpace:space];
    CGColorSpaceRelease(space);
    return true;
}
int mf_frame(void *h, void *buf, int *dims, double *times) {
    @autoreleasepool {
        MFMovie *m = (__bridge MFMovie *)h;
        if (m.player.currentItem.status == AVPlayerItemStatusFailed) {

            return -1;
        }
        double now = NSProcessInfo.processInfo.systemUptime;
        if (m.playing && !m.seeking && m.player.rate == 0 && m.player.status == AVPlayerStatusReadyToPlay &&
            now - m.lastResume > 0.3) {
            m.lastResume = now;
            [m.player playImmediatelyAtRate:1.0];
        }
        CMTime t = m.player.currentTime;
        times[0] = fmax(0, CMTimeGetSeconds(t));
        times[1] = fmax(0, CMTimeGetSeconds(m.player.currentItem.duration));
        if (m.ended) {
            m.ended = NO;
            return 2;
        }
        if (![m.output hasNewPixelBufferForItemTime:t])
            return 0;
        CVPixelBufferRef pix = [m.output copyPixelBufferForItemTime:t itemTimeForDisplay:NULL];
        if (!pix)
            return 0;
        CIImage *im = [CIImage imageWithCVPixelBuffer:pix];
        AVAssetTrack *track = [m.player.currentItem.asset tracksWithMediaType:AVMediaTypeVideo].firstObject;
        if (track)
            im = [im imageByApplyingTransform:track.preferredTransform];
        bool ok = copyImage(m.ci, im, buf, dims, m.preview ? 640 : 1920);
        CVPixelBufferRelease(pix);
        return ok ? 1 : -1;
    }
}
void mf_close(void *h) {
    @autoreleasepool {
        MFMovie *m = CFBridgingRelease(h);
        [m.player pause];
    }
}
bool mf_poster(const char *path, void *buf, int *dims) {
    @autoreleasepool {
        AVAsset *asset = [AVURLAsset URLAssetWithURL:[NSURL fileURLWithPath:str(path)] options:nil];
        AVAssetImageGenerator *g = [AVAssetImageGenerator assetImageGeneratorWithAsset:asset];
        g.appliesPreferredTrackTransform = YES;
        g.maximumSize = CGSizeMake(256, 256);
        CGImageRef pic = [g copyCGImageAtTime:kCMTimeZero actualTime:NULL error:nil];
        if (!pic)
            return false;
        bool ok =
            copyImage([CIContext contextWithOptions:nil], [CIImage imageWithCGImage:pic], buf, dims, 256);
        CGImageRelease(pic);
        return ok;
    }
}

static NSString *origin(NSURL *url) {
    if (![url.scheme.lowercaseString isEqual:@"https"] || !url.host || url.user || url.password)
        return @"";
    NSString *port =
        url.port && url.port.integerValue != 443 ? [@":" stringByAppendingString:url.port.stringValue] : @"";
    return [NSString stringWithFormat:@"https://%@%@", url.host.lowercaseString, port];
}
@interface MFWeb : NSObject <WKNavigationDelegate, WKUIDelegate, WKScriptMessageHandler, NSWindowDelegate,
                             WKDownloadDelegate>
@property(strong) WKWebView *view;
@property(strong) NSWindow *floating;
@property(strong) NSMutableArray<NSString *> *messages;
@property(strong) NSArray *origins;
@property(strong) NSMutableArray<NSNumber *> *choices;
@property(copy) void (^capture)(WKPermissionDecision);
@property int permission;
@property BOOL clearing;
@property(strong) id keys;
@end
@implementation MFWeb
- (void)push:(NSString *)msg {
    if (msg.length <= 8192 && self.messages.count < 64)
        [self.messages addObject:msg];
}
- (void)userContentController:(WKUserContentController *)ctl didReceiveScriptMessage:(WKScriptMessage *)msg {
    WKSecurityOrigin *o = msg.frameInfo.securityOrigin;
    NSString *from = [NSString stringWithFormat:@"%@://%@%@", o.protocol, o.host,
                                                o.port && o.port != 443
                                                    ? [@":" stringByAppendingString:@(o.port).stringValue]
                                                    : @""];
    if (!msg.frameInfo.mainFrame || ![from isEqual:self.origins.firstObject] ||
        ![msg.body isKindOfClass:NSString.class])
        return;
    if ([msg.body hasPrefix:@"mf:"] || [msg.body hasPrefix:@"notice:"] || [msg.body isEqual:@"ask:0"])
        [self push:msg.body];
}
- (void)webView:(WKWebView *)web
    decidePolicyForNavigationAction:(WKNavigationAction *)a
                    decisionHandler:(void (^)(WKNavigationActionPolicy))done {
    NSURL *url = a.request.URL;
    BOOL safe = [self.origins containsObject:origin(url)] || [url.absoluteString isEqual:@"about:blank"];
    if (!a.targetFrame.mainFrame && a.targetFrame) {
        done(WKNavigationActionPolicyAllow);
        return;
    }
    if (!safe) {
        if (a.navigationType == WKNavigationTypeLinkActivated && origin(url).length)
            [NSWorkspace.sharedWorkspace openURL:url];
        else
            [self push:@"blocked"];
        done(WKNavigationActionPolicyCancel);
        return;
    }
    if (a.shouldPerformDownload) {
        done(WKNavigationActionPolicyDownload);
        return;
    }
    if (!a.targetFrame) {
        [web loadRequest:a.request];
        done(WKNavigationActionPolicyCancel);
        return;
    }
    done(WKNavigationActionPolicyAllow);
}
- (void)webView:(WKWebView *)web
    decidePolicyForNavigationResponse:(WKNavigationResponse *)r
                      decisionHandler:(void (^)(WKNavigationResponsePolicy))done {
    if (r.isForMainFrame && ![self.origins containsObject:origin(r.response.URL)] &&
        ![r.response.URL.absoluteString isEqual:@"about:blank"]) {
        done(WKNavigationResponsePolicyCancel);
        return;
    }
    done(r.canShowMIMEType ? WKNavigationResponsePolicyAllow : WKNavigationResponsePolicyDownload);
}
- (void)webView:(WKWebView *)web
     navigationAction:(WKNavigationAction *)a
    didBecomeDownload:(WKDownload *)download {
    download.delegate = self;
}
- (void)webView:(WKWebView *)web
    navigationResponse:(WKNavigationResponse *)r
     didBecomeDownload:(WKDownload *)download {
    download.delegate = self;
}
- (void)download:(WKDownload *)download
    decideDestinationUsingResponse:(NSURLResponse *)r
                 suggestedFilename:(NSString *)name
                 completionHandler:(void (^)(NSURL *))done {
    NSSavePanel *panel = NSSavePanel.savePanel;
    panel.nameFieldStringValue = name.lastPathComponent;
    [panel beginWithCompletionHandler:^(NSModalResponse result) {
      done(result == NSModalResponseOK ? panel.URL : nil);
    }];
}
- (void)webView:(WKWebView *)web
    runOpenPanelWithParameters:(WKOpenPanelParameters *)params
              initiatedByFrame:(WKFrameInfo *)frame
             completionHandler:(void (^)(NSArray<NSURL *> *))done {
    NSOpenPanel *panel = NSOpenPanel.openPanel;
    panel.allowsMultipleSelection = params.allowsMultipleSelection;
    [panel beginWithCompletionHandler:^(NSModalResponse result) {
      done(result == NSModalResponseOK ? panel.URLs : nil);
    }];
}
- (void)webView:(WKWebView *)web
    requestMediaCapturePermissionForOrigin:(WKSecurityOrigin *)o
                          initiatedByFrame:(WKFrameInfo *)frame
                                      type:(WKMediaCaptureType)type
                           decisionHandler:(void (^)(WKPermissionDecision))done {
    if (!frame.isMainFrame || ![self.origins.firstObject isEqual:origin(frame.request.URL)] || self.capture) {
        done(WKPermissionDecisionDeny);
        return;
    }
    if (type == WKMediaCaptureTypeCameraAndMicrophone) {
        done(self.choices[1].intValue == 0 || self.choices[2].intValue == 0 ? WKPermissionDecisionDeny
                                                                            : WKPermissionDecisionPrompt);
        return;
    }
    int i = type == WKMediaCaptureTypeCamera ? 1 : 2;
    if (self.choices[i].intValue < 0) {
        self.capture = done;
        self.permission = i;
        [self push:[@"ask:" stringByAppendingString:@(i).stringValue]];
    } else
        done(self.choices[i].boolValue ? WKPermissionDecisionGrant : WKPermissionDecisionDeny);
}
- (void)webView:(WKWebView *)web didFinishNavigation:(WKNavigation *)nav {
    [self push:[@"loaded:" stringByAppendingString:web.URL.absoluteString ?: @""]];
    if (self.choices[0].intValue >= 0)
        [web evaluateJavaScript:[NSString stringWithFormat:@"window.mfAllow?.(%d)", self.choices[0].intValue]
              completionHandler:nil];
}
- (void)webView:(WKWebView *)web didFailProvisionalNavigation:(WKNavigation *)nav withError:(NSError *)error {
    if (error.code != NSURLErrorCancelled)
        [self push:@"offline"];
}
- (void)webViewWebContentProcessDidTerminate:(WKWebView *)web {
    [self push:@"offline"];
}
- (BOOL)windowShouldClose:(NSWindow *)sender {
    [self push:@"closed"];
    return NO;
}
@end

void *mf_web(const char *url, const char *origins, const char *script, const unsigned char *uuid,
             bool clear) {
    MFWeb *w = [MFWeb new];
    w.messages = [NSMutableArray new];
    w.origins = [str(origins) componentsSeparatedByString:@"\n"];
    w.choices = [@[ @-1, @-1, @-1, @-1, @-1 ] mutableCopy];
    WKWebViewConfiguration *config = [WKWebViewConfiguration new];
    if (@available(macOS 14.0, *)) {
        config.websiteDataStore =
            [WKWebsiteDataStore dataStoreForIdentifier:[[NSUUID alloc] initWithUUIDBytes:uuid]];
    } else
        config.websiteDataStore = WKWebsiteDataStore.nonPersistentDataStore;
    if (clear) {
        w.clearing = YES;
        [config.websiteDataStore removeDataOfTypes:WKWebsiteDataStore.allWebsiteDataTypes
                                     modifiedSince:NSDate.distantPast
                                 completionHandler:^{
                                   [w push:@"cleared"];
                                 }];
        return (__bridge_retained void *)w;
    }
    [config.userContentController addScriptMessageHandler:w name:@"mf"];
    NSString *notice =
        @"(()=>{let perm='default',wait=[],items=new Map(),id=0;const "
        @"send=x=>window.webkit.messageHandlers.mf.postMessage(x);"
         "window.mfAllow=n=>{perm=n===1?'granted':n===0?'denied':'default';wait.splice(0).forEach(f=>f(perm))"
         "};"
         "window.mfClick=k=>items.get(k)?.dispatchEvent(new Event('click'));"
         "class Alert extends EventTarget{static get permission(){return perm}static "
         "requestPermission(cb){if(perm!=='default'){cb?.(perm);return "
         "Promise.resolve(perm)}send('ask:0');return new Promise(f=>wait.push(p=>{cb?.(p);f(p)}))}"
         "constructor(title,opt={}){super();if(perm!=='granted')return;this.id=++id;items.set(id,this);if("
         "items.size>32)items.delete(items.keys().next().value);"
         "send('notice:'+JSON.stringify({title:String(title).slice(0,200),text:String(opt.body||'').slice(0,"
         "512),id,silent:!!opt.silent,tag:String(opt.tag||'').slice(0,200)}));this.addEventListener('click',"
         "e=>this.onclick?.(e))}close(){items.delete(this.id)}}"
         "Object.defineProperty(window,'Notification',{value:Alert,configurable:true})})();";
    NSString *js =
        [str(script) stringByReplacingOccurrencesOfString:@"let ticket;"
                                               withString:[@"let ticket;" stringByAppendingString:notice]];
    [config.userContentController
        addUserScript:[[WKUserScript alloc] initWithSource:js
                                             injectionTime:WKUserScriptInjectionTimeAtDocumentStart
                                          forMainFrameOnly:YES]];
    w.view = [[WKWebView alloc] initWithFrame:NSMakeRect(0, 0, 800, 600) configuration:config];
    __weak MFWeb *weak = w;
    w.keys = [NSEvent
        addLocalMonitorForEventsMatchingMask:NSEventMaskKeyDown
                                     handler:^NSEvent *(NSEvent *e) {
                                       MFWeb *web = weak;
                                       NSResponder *r = e.window.firstResponder;
                                       if (!web || web.view.hidden || ![r isKindOfClass:NSView.class] ||
                                           ![(NSView *)r isDescendantOf:web.view] ||
                                           !(e.modifierFlags & NSEventModifierFlagCommand))
                                           return e;
                                       NSString *k = e.charactersIgnoringModifiers.lowercaseString;
                                       if ([k isEqual:@"d"] && (e.modifierFlags & NSEventModifierFlagShift))
                                           [web push:@"detach"];
                                       else if ([k isEqual:@"="] || [k isEqual:@"+"])
                                           [web push:@"plus"];
                                       else if ([k isEqual:@"-"])
                                           [web push:@"minus"];
                                       else if ([k isEqual:@"0"])
                                           [web push:@"reset"];
                                       else if (k.integerValue >= 1 && k.integerValue <= 9)
                                           [web push:[NSString
                                                         stringWithFormat:@"key:%ld", k.integerValue - 1]];
                                       else
                                           return e;
                                       return nil;
                                     }];
    w.view.navigationDelegate = w;
    w.view.UIDelegate = w;
    [w.view loadRequest:[NSURLRequest requestWithURL:[NSURL URLWithString:str(url)]]];
    return (__bridge_retained void *)w;
}
void mf_web_permission(void *ptr, int index, int answer) {
    MFWeb *w = (__bridge MFWeb *)ptr;
    w.choices[index] = @(answer);
    if (!index)
        [w.view evaluateJavaScript:[NSString stringWithFormat:@"window.mfAllow?.(%d)", answer]
                 completionHandler:nil];
    if (w.capture && index == w.permission) {
        w.capture(answer == 1 ? WKPermissionDecisionGrant : WKPermissionDecisionDeny);
        w.capture = nil;
    }
}
void mf_web_click(void *ptr, int token) {
    MFWeb *w = (__bridge MFWeb *)ptr;
    [w.view evaluateJavaScript:[NSString stringWithFormat:@"window.mfClick?.(%d)", token]
             completionHandler:nil];
}
void mf_web_close(void *ptr) {
    MFWeb *w = CFBridgingRelease(ptr);
    if (w.keys)
        [NSEvent removeMonitor:w.keys];
    if (w.capture)
        w.capture(WKPermissionDecisionDeny);
    [w.view.configuration.userContentController removeScriptMessageHandlerForName:@"mf"];
    [w.view stopLoading];
    [w.view removeFromSuperview];
    [w.floating close];
}
bool mf_web_event(void *ptr, char *buf, size_t len) {
    MFWeb *w = (__bridge MFWeb *)ptr;
    if (!w.messages.count)
        return false;
    NSString *msg = w.messages.firstObject;
    [w.messages removeObjectAtIndex:0];
    return [msg getCString:buf maxLength:len encoding:NSUTF8StringEncoding];
}
void *mf_web_host(void *ptr) { return (__bridge void *)[(__bridge MFWeb *)ptr floating].contentView; }
void mf_web_focus(void *ptr) {
    MFWeb *w = (__bridge MFWeb *)ptr;
    [w.view.window makeFirstResponder:w.view];
}
void mf_web_show(void *ptr, void *parent, int top, bool show, bool detach, int zoom, const char *title,
                 int *r, bool *max) {
    MFWeb *w = (__bridge MFWeb *)ptr;
    if (w.clearing)
        return;
    NSView *host = (__bridge NSView *)parent;
    if (detach) {
        if (!w.floating) {
            BOOL saved = r[2] >= 300 && r[3] >= 200 && r[2] < 12000 && r[3] < 12000;
            NSRect frame = saved ? NSMakeRect(r[0], r[1], r[2], r[3]) : NSMakeRect(0, 0, 940, 640);
            w.floating = [[NSWindow alloc]
                initWithContentRect:frame
                          styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskResizable |
                                    NSWindowStyleMaskClosable | NSWindowStyleMaskMiniaturizable
                            backing:NSBackingStoreBuffered
                              defer:NO];
            w.floating.releasedWhenClosed = NO;
            w.floating.delegate = w;
            if (!saved || !w.floating.screen)
                [w.floating center];
            else
                [w.floating setFrame:frame display:YES];
            if (*max)
                [w.floating zoom:nil];
            [w.floating makeKeyAndOrderFront:nil];
        }
        w.floating.title = str(title);
        host = w.floating.contentView;
        NSRect f = w.floating.frame;
        *max = w.floating.zoomed;
        if (!*max) {
            r[0] = f.origin.x;
            r[1] = f.origin.y;
            r[2] = f.size.width;
            r[3] = f.size.height;
        }
    } else if (w.floating) {
        [w.view removeFromSuperview];
        [w.floating close];
        w.floating = nil;
    }
    if (w.view.superview != host) {
        [w.view removeFromSuperview];
        [host addSubview:w.view];
    }
    NSRect frame = host.bounds;
    CGFloat inset = detach ? 0 : top / MAX(1, host.window.backingScaleFactor);
    frame.size.height = MAX(0, frame.size.height - inset);
    if (host.flipped)
        frame.origin.y += inset;
    if (!NSEqualRects(frame, w.view.frame))
        w.view.frame = frame;
    w.view.hidden = !show;
    if (w.view.pageZoom != zoom / 100.)
        w.view.pageZoom = zoom / 100.;
}

#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>
extern bool mf_save_promised(const void *, size_t, const char *);
extern void mf_drop_promise(const void *);
@interface MFPromise : NSObject <NSFilePromiseProviderDelegate, NSDraggingSource>
@property(copy) NSString *name;
@property const void *task;
@property size_t index;
@end
@implementation MFPromise
- (void)dealloc {
    mf_drop_promise(_task);
}
- (NSDragOperation)draggingSession:(NSDraggingSession *)session
    sourceOperationMaskForDraggingContext:(NSDraggingContext)context {
    return context == NSDraggingContextOutsideApplication ? NSDragOperationCopy : NSDragOperationNone;
}
- (NSString *)filePromiseProvider:(NSFilePromiseProvider *)provider fileNameForType:(NSString *)type {
    return self.name;
}
- (NSOperationQueue *)operationQueueForFilePromiseProvider:(NSFilePromiseProvider *)provider {
    static NSOperationQueue *queue;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
      queue = [NSOperationQueue new];
      queue.maxConcurrentOperationCount = 2;
    });
    return queue;
}
- (void)filePromiseProvider:(NSFilePromiseProvider *)provider
          writePromiseToURL:(NSURL *)url
          completionHandler:(void (^)(NSError *))done {
    BOOL ok = url.isFileURL && mf_save_promised(self.task, self.index, url.fileSystemRepresentation);
    done(ok ? nil : [NSError errorWithDomain:NSCocoaErrorDomain code:NSFileWriteUnknownError userInfo:nil]);
}
@end
bool mf_export(const void **tasks, const char **names, size_t count) {
    NSMutableArray *items = [NSMutableArray new];
    NSEvent *event = dragEvent;
    NSView *view = event.window.contentView;
    NSPoint pos = [view convertPoint:event.locationInWindow fromView:nil];
    MFPromise *source = nil;
    for (size_t i = 0; i < count; i++) {
        MFPromise *p = [MFPromise new];
        p.task = tasks[i];
        p.index = i;
        p.name = str(names[i]);
        source = p;
        UTType *type = [UTType typeWithFilenameExtension:p.name.pathExtension] ?: UTTypeData;
        NSFilePromiseProvider *provider = [[NSFilePromiseProvider alloc] initWithFileType:type.identifier
                                                                                 delegate:p];
        provider.userInfo = p;
        NSDraggingItem *item = [[NSDraggingItem alloc] initWithPasteboardWriter:provider];
        [item setDraggingFrame:NSMakeRect(pos.x - 16 + i * 3, pos.y - 16, 32, 32)
                      contents:[NSWorkspace.sharedWorkspace iconForContentType:type]];
        [items addObject:item];
    }
    if (!view || !event || !(NSEvent.pressedMouseButtons & 1))
        return false;
    return [view beginDraggingSessionWithItems:items event:event source:source] != nil;
}
bool mf_pointer(float *xy) {
    NSWindow *window = [NSApp windowWithWindowNumber:[NSWindow windowNumberAtPoint:NSEvent.mouseLocation
                                                         belowWindowWithWindowNumber:0]];
    NSView *v = window.contentView;
    if (!v)
        return false;
    NSPoint p = [v convertPoint:window.mouseLocationOutsideOfEventStream fromView:nil];
    xy[0] = p.x * window.backingScaleFactor;
    xy[1] = (v.flipped ? p.y : v.bounds.size.height - p.y) * window.backingScaleFactor;
    return true;
}

bool mf_default(void) {
    NSURL *app = [NSWorkspace.sharedWorkspace
        URLForApplicationToOpenURL:[NSURL URLWithString:@"mattermost://example.invalid/"]];
    return
        [app.URLByResolvingSymlinksInPath isEqual:NSBundle.mainBundle.bundleURL.URLByResolvingSymlinksInPath];
}
void mf_associate(void) {
    [NSWorkspace.sharedWorkspace setDefaultApplicationAtURL:NSBundle.mainBundle.bundleURL
                                       toOpenURLsWithScheme:@"mattermost"
                                          completionHandler:nil];
}
void mf_link(const char *url) {
    NSURL *target = [NSURL URLWithString:str(url)];
    if (mf_default() && [target.scheme isEqual:@"mattermost"])
        [NSWorkspace.sharedWorkspace openURL:target];
}
