// Linked only into the native regression test executable.
#import <Cocoa/Cocoa.h>
#import <dispatch/dispatch.h>

static NSStatusBarButton *findButton(NSView *view) {
    if ([view isKindOfClass:NSStatusBarButton.class]) return (id)view;
    for (NSView *child in view.subviews) {
        NSStatusBarButton *button = findButton(child);
        if (button) return button;
    }
    return nil;
}
static NSStatusBarButton *statusButton(void) {
    for (NSWindow *window in NSApp.windows) {
        NSStatusBarButton *button = findButton(window.contentView);
        if (button) return button;
    }
    return nil;
}
static BOOL panelVisible(void) {
    for (NSWindow *window in NSApp.windows) {
        if (window.isVisible && NSEqualSizes(window.frame.size, NSMakeSize(380, 650))) return YES;
    }
    return NO;
}
static void clickButton(NSStatusBarButton *button) {
    NSPoint center = [button convertPoint:NSMakePoint(NSMidX(button.bounds), NSMidY(button.bounds)) toView:nil];
    NSTimeInterval now = NSProcessInfo.processInfo.systemUptime;
    NSEvent *(^mouse)(NSEventType) = ^(NSEventType type) {
        return [NSEvent mouseEventWithType:type location:center modifierFlags:0 timestamp:now
                              windowNumber:button.window.windowNumber context:nil eventNumber:1 clickCount:1 pressure:1];
    };
    [NSApp postEvent:mouse(NSEventTypeLeftMouseUp) atStart:YES];
    [button mouseDown:mouse(NSEventTypeLeftMouseDown)];
}

static NSWindow *other;
static NSRunningApplication *original;
static int stage, attempts, checkedKeyWindows;
static BOOL checkingOpen;
// Hidden at launch, open, dismissed by another window, reopened, dismissed by the button.
static const BOOL expectedVisible[] = {NO, YES, NO, YES, NO};
static void tick(void) {
    NSStatusBarButton *button = statusButton();
    if (++attempts > 50) { fprintf(stderr, "timed out waiting for the native button or window\n"); exit(2); }
    if (button) {
        BOOL visible = panelVisible();
        BOOL selected = button.cell.isHighlighted;
        BOOL expected = expectedVisible[stage];
        if (visible != expected) goto nextTurn;
        fprintf(stderr, "stage=%d visible=%d highlighted=%d\n", stage, visible, selected);
        if (selected != expected) {
            [original activateWithOptions:0];
            exit(3);
        }
        switch (stage++) {
            case 0: case 2: case 3: {
                checkingOpen = NO;
                [NSRunLoop.mainRunLoop performBlock:^{
                clickButton(button);
                checkingOpen = !visible;
                // Inspect the first main-queue turn after AppKit finishes tracking the click.
                // Waiting for the next window check would miss a flash during a cold open.
                dispatch_async(dispatch_get_main_queue(), ^{
                    BOOL highlighted = button.cell.isHighlighted;
                    fprintf(stderr, "after click: expected=%d highlighted=%d\n", !visible, highlighted);
                    if (highlighted != !visible) {
                        [original activateWithOptions:0];
                        exit(4);
                    }
                });
                }];
                break;
            }
            case 1:
                checkingOpen = NO;
                other = [[NSWindow alloc] initWithContentRect:NSMakeRect(50,50,120,60) styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
                other.title = @"Token Monitor 焦点测试";
                [other makeKeyAndOrderFront:nil];
                break;
            default:
                if (checkedKeyWindows != 2) { fprintf(stderr, "missing panel key events\n"); exit(5); }
                [original activateWithOptions:0];
                exit(0);
        }
    }
nextTurn:
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 750*NSEC_PER_MSEC), dispatch_get_main_queue(), ^{tick();});
}
__attribute__((constructor)) static void startCheck(void) {
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC), dispatch_get_main_queue(), ^{
        CFRunLoopObserverRef observer = CFRunLoopObserverCreateWithHandler(NULL, kCFRunLoopBeforeWaiting, true, 0, ^(CFRunLoopObserverRef o, CFRunLoopActivity activity) {
            if (checkingOpen && !statusButton().cell.isHighlighted) {
                fprintf(stderr, "unselected button at a run-loop frame boundary after opening click\n");
                exit(6);
            }
        });
        CFRunLoopAddObserver(CFRunLoopGetMain(), observer, kCFRunLoopCommonModes);
        CFRelease(observer);
        [NSNotificationCenter.defaultCenter addObserverForName:NSWindowDidBecomeKeyNotification object:nil queue:nil usingBlock:^(NSNotification *note) {
            NSWindow *window = note.object;
            if (!NSEqualSizes(window.frame.size, NSMakeSize(380, 650))) return;
            checkedKeyWindows++;
            if (!statusButton().cell.isHighlighted) {
                fprintf(stderr, "panel became key before the menu bar button was highlighted\n");
                exit(5);
            }
        }];
        original = NSWorkspace.sharedWorkspace.frontmostApplication;
        tick();
    });
}
