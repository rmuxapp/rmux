// Run in a macOS desktop session from the repository root.
// mise exec -- clang -fobjc-arc -fblocks -Icrates/rmux-desktop/src scripts/test-agent-popover.m -framework
// AppKit -o target/test-agent-popover && target/test-agent-popover
#import "agent_popover.m"
static uint64_t chosen = 123;
static void capture(uint64_t value) { chosen = value; }
static void tick(void) { [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.25]]; }
int main(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
        [NSApp finishLaunching];
        void *ptr = rmux_menu_create(capture);
        RMuxActivity *a = (__bridge RMuxActivity *)ptr;
        NSDictionary *menu = @{
            @"pending" : @[
                @{
                    @"id" : @1,
                    @"workspace" : @"Storefront",
                    @"detail" : @"Codex · Checkout",
                    @"status" : @"Approval"
                },
                @{
                    @"id" : @2,
                    @"workspace" : @"Documentation",
                    @"detail" : @"Claude Code · Handbook",
                    @"status" : @"Question"
                }
            ],
            @"running" : @[
                @{
                    @"id" : @3,
                    @"workspace" : @"Payments API",
                    @"detail" : @"Codex · Service",
                    @"status" : @"Working",
                    @"progress" : @48
                },
                @{
                    @"id" : @4,
                    @"workspace" : @"Storefront",
                    @"detail" : @"Claude Code · Frontend",
                    @"status" : @"Working",
                    @"progress" : @76
                }
            ],
            @"done" : @[ @{
                @"id" : @5,
                @"workspace" : @"Infrastructure",
                @"detail" : @"Claude Code · Release",
                @"status" : @"Done"
            } ],
            @"agents_key" : @"⌥⌘A",
            @"mission_key" : @"⌥⌘O"
        };
        NSData *payload = [NSJSONSerialization dataWithJSONObject:@{
            @"menu" : menu,
            @"summary" : @"rmux Agents",
            @"progress" : @62
        }
                                                          options:0
                                                            error:NULL];
        rmux_menu_update(ptr, payload.bytes, payload.length);
        tick();
        a.popover.animates = NO;
        [a.item.button performClick:nil];
        tick();
        NSCAssert(a.popover.shown && a.rows.count == 7, @"popover failed");
        NSCAssert(a.badge.count == 2 && !a.badge.hidden && a.spinner.hidden, @"activity state");
        NSEvent *down = [NSEvent keyEventWithType:NSEventTypeKeyDown
                                         location:NSZeroPoint
                                    modifierFlags:0
                                        timestamp:0
                                     windowNumber:a.view.window.windowNumber
                                          context:nil
                                       characters:@"\uF701"
                      charactersIgnoringModifiers:@"\uF701"
                                        isARepeat:NO
                                          keyCode:125];
        [a.view.window sendEvent:down];
        [a.view.window sendEvent:down];
        NSCAssert(a.view.window.firstResponder == a.rows[1], @"down arrow navigation");
        [a update:@{@"menu" : menu, @"progress" : NSNull.null}];
        tick();
        NSCAssert(a.view.window.firstResponder == a.rows[1] && !a.spinner.hidden, @"refresh");
        [a update:@{@"menu" : @{@"idle" : @1}, @"progress" : NSNull.null}];
        tick();
        NSCAssert(a.rows.count == 2 && a.badge.hidden && a.spinner.hidden, @"idle");
        NSCAssert(a.view.window.firstResponder != a.rows[0], @"stale selection");
        rmux_menu_update(ptr, payload.bytes, payload.length);
        [a.rows[2] performClick:nil];
        tick();
        NSCAssert(chosen == 3 && !a.popover.shown, @"jump");
        [a toggle:nil];
        tick();
        [a.rows.lastObject performClick:nil];
        tick();
        NSCAssert(chosen == UINT64_MAX, @"mission");
        rmux_menu_destroy(ptr);
        NSLog(@"native checks passed");
    }
}
