// Native, main-thread-only companion to agent_menu.rs. No PTY access here.
#import <AppKit/AppKit.h>

typedef void (*RMuxPick)(uint64_t);
static const CGFloat Width = 380;

static NSImage *logo(void) {
    static NSImage *image;
    if (!image) {
        NSString *svg = @"<svg xmlns='http://www.w3.org/2000/svg' width='18' height='16'>"
                         "<path fill-rule='evenodd' d='M1 0h6q1 0 1 1v14q0 1-1 1H1q-1 0-1-1V1q0-1 1-1zM2 "
                         "5l2.2 3L2 11l1.4 1L6.5 8 3.4 4z'/>"
                         "<rect x='10' y='0' width='8' height='7' rx='1'/><rect x='10' y='9' width='8' "
                         "height='7' rx='1'/></svg>";
        image = [[NSImage alloc] initWithData:[svg dataUsingEncoding:NSUTF8StringEncoding]];
        if (!image)
            image = [NSImage imageWithSystemSymbolName:@"terminal" accessibilityDescription:@"rmux"];
        image.template = YES;
    }
    return image;
}

static void fill(NSRect rect, CGFloat radius, NSColor *color) {
    [color setFill];
    [[NSBezierPath bezierPathWithRoundedRect:rect xRadius:radius yRadius:radius] fill];
}

static void text(NSString *value, NSRect rect, CGFloat size, CGFloat weight, NSColor *color,
                 NSTextAlignment alignment) {
    NSMutableParagraphStyle *style = [NSMutableParagraphStyle new];
    style.lineBreakMode = NSLineBreakByTruncatingTail;
    style.alignment = alignment;
    [value drawInRect:rect
        withAttributes:@{
            NSFontAttributeName : [NSFont systemFontOfSize:size weight:weight],
            NSForegroundColorAttributeName : color,
            NSParagraphStyleAttributeName : style
        }];
}

// The coordinates of all progress arcs are in flipped views.
static void ring(NSPoint center, CGFloat radius, CGFloat fraction, NSColor *color) {
    NSBezierPath *path = [NSBezierPath bezierPath];
    [path appendBezierPathWithArcWithCenter:center radius:radius startAngle:-90 endAngle:270];
    path.lineWidth = 2;
    [[color colorWithAlphaComponent:0.25] setStroke];
    [path stroke];
    if (fraction <= 0)
        return;
    [path removeAllPoints];
    [path appendBezierPathWithArcWithCenter:center
                                     radius:radius
                                 startAngle:-90
                                   endAngle:-90 + 360 * fraction];
    [color setStroke];
    [path stroke];
}

// Keep the entire status button clickable while activity is indeterminate.
@interface RMuxSpinner : NSProgressIndicator
@end
@implementation RMuxSpinner
- (NSView *)hitTest:(NSPoint)p {
    return nil;
}
@end

@interface RMuxBadge : NSView
@property NSInteger count;
@end
@implementation RMuxBadge
- (BOOL)isFlipped {
    return YES;
}
- (NSView *)hitTest:(NSPoint)p {
    return nil;
}
- (void)drawRect:(NSRect)rect {
    fill(self.bounds, 8, [NSColor colorWithSRGBRed:1 green:0.78 blue:0.39 alpha:1]);
    NSString *count = self.count > 99 ? @"99+" : @(self.count).stringValue;
    text(count, NSOffsetRect(self.bounds, 0, 1), 11, NSFontWeightBold, NSColor.blackColor,
         NSTextAlignmentCenter);
}
@end

@interface RMuxList : NSView
@end
@implementation RMuxList
- (BOOL)isFlipped {
    return YES;
}
@end

// Keep real AppKit buttons for accessibility, keyboard focus and mouse tracking.
@interface RMuxAgentRow : NSButton
@property(copy) NSString *detail, *status, *symbol, *key;
@property(strong) NSColor *tint;
@property(strong) NSNumber *percent;
@property uint64_t identifierValue;
@property BOOL hovered;
@property(strong) NSTrackingArea *area;
@end
@implementation RMuxAgentRow
- (BOOL)isFlipped {
    return YES;
}
- (BOOL)acceptsFirstResponder {
    return YES;
}
- (void)updateTrackingAreas {
    [super updateTrackingAreas];
    if (self.area)
        [self removeTrackingArea:self.area];
    self.area = [[NSTrackingArea alloc]
        initWithRect:NSZeroRect
             options:NSTrackingMouseEnteredAndExited | NSTrackingActiveAlways | NSTrackingInVisibleRect
               owner:self
            userInfo:nil];
    [self addTrackingArea:self.area];
}
- (void)mouseEntered:(NSEvent *)e {
    self.hovered = YES;
    self.needsDisplay = YES;
}
- (void)mouseExited:(NSEvent *)e {
    self.hovered = NO;
    self.needsDisplay = YES;
}
- (void)drawRect:(NSRect)rect {
    CGFloat w = NSWidth(self.bounds), mid = NSMidY(self.bounds);
    if (self.hovered || self.highlighted || self.window.firstResponder == self)
        fill(self.bounds, 8, [NSColor.labelColor colorWithAlphaComponent:0.10]);
    if (self.percent) {
        ring(NSMakePoint(20, mid), 7.5, self.percent.doubleValue / 100., self.tint);
    } else {
        NSImage *symbol = [NSImage imageWithSystemSymbolName:self.symbol accessibilityDescription:nil];
        NSImageSymbolConfiguration *config =
            [NSImageSymbolConfiguration configurationWithPaletteColors:@[ self.tint ]];
        [[symbol imageWithSymbolConfiguration:config] drawInRect:NSMakeRect(11, mid - 9, 18, 18)];
    }
    if (self.status) {
        text(self.title, NSMakeRect(39, self.detail.length ? 6 : mid - 9, w - 155, 19), 14,
             NSFontWeightSemibold, NSColor.labelColor, NSTextAlignmentLeft);
        text(self.detail, NSMakeRect(39, 26, w - 155, 17), 12, NSFontWeightRegular,
             NSColor.secondaryLabelColor, NSTextAlignmentLeft);
        text(self.status, NSMakeRect(w - 110, mid - 8, 79, 17), 12, NSFontWeightMedium, self.tint,
             NSTextAlignmentRight);
        text(@"›", NSMakeRect(w - 22, mid - 12, 16, 24), 19, NSFontWeightRegular, NSColor.secondaryLabelColor,
             NSTextAlignmentCenter);
    } else {
        text(self.title, NSMakeRect(39, mid - 9, w - 194, 19), 13, NSFontWeightMedium, NSColor.labelColor,
             NSTextAlignmentLeft);
        if (self.key.length) {
            NSFont *font = [NSFont monospacedSystemFontOfSize:11 weight:NSFontWeightMedium];
            NSMutableParagraphStyle *style = [NSMutableParagraphStyle new];
            style.alignment = NSTextAlignmentCenter;
            style.lineBreakMode = NSLineBreakByTruncatingTail;
            NSMutableAttributedString *label = [[NSMutableAttributedString alloc]
                initWithString:self.key
                    attributes:@{
                        NSFontAttributeName : font,
                        NSForegroundColorAttributeName : NSColor.labelColor,
                        NSParagraphStyleAttributeName : style
                    }];
            // Match the modifier gap in keycap.rs without changing the binding.
            NSCharacterSet *modifiers = [NSCharacterSet characterSetWithCharactersInString:@"⌃⌥⇧⌘"];
            if ([self.key rangeOfCharacterFromSet:NSCharacterSet.whitespaceCharacterSet].location ==
                NSNotFound) {
                NSUInteger n = 0;
                while (n + 1 < self.key.length && [modifiers characterIsMember:[self.key characterAtIndex:n]])
                    n++;
                if (n)
                    [label addAttribute:NSKernAttributeName value:@2.5 range:NSMakeRange(0, n)];
            }
            CGFloat size = MIN(134, MAX(18, ceil(label.size.width) + 10));
            NSRect box = NSMakeRect(w - size - 10, mid - 9.5, size, 19);
            fill(box, 4, NSColor.separatorColor);
            fill(NSMakeRect(box.origin.x + 1, box.origin.y + 1, size - 2, 16), 3,
                 NSColor.controlBackgroundColor);
            [label drawInRect:NSInsetRect(NSOffsetRect(box, 0, 2), 4, 0)];
        }
    }
}
@end

@interface RMuxActivity : NSViewController
@property RMuxPick pick;
@property(strong) NSStatusItem *item;
@property(strong) NSPopover *popover;
@property(strong) RMuxBadge *badge;
@property(strong) NSProgressIndicator *spinner;
@property(strong) NSScrollView *scroll;
@property(strong) NSDictionary *snapshot;
@property(strong) NSMutableArray<RMuxAgentRow *> *rows;
@end

@implementation RMuxActivity
- (void)loadView {
    self.view = [[RMuxList alloc] initWithFrame:NSMakeRect(0, 0, Width, 240)];
}

- (instancetype)init {
    if (!(self = [super initWithNibName:nil bundle:nil]))
        return nil;
    _item = [NSStatusBar.systemStatusBar statusItemWithLength:NSVariableStatusItemLength];
    _item.button.target = self;
    _item.button.action = @selector(toggle:);
    _badge = [RMuxBadge new];
    [_item.button addSubview:_badge];
    _spinner = [RMuxSpinner new];
    _spinner.style = NSProgressIndicatorStyleSpinning;
    _spinner.controlSize = NSControlSizeSmall;
    [_item.button addSubview:_spinner];
    _popover = [NSPopover new];
    _popover.behavior = NSPopoverBehaviorTransient;
    _popover.contentViewController = self;
    return self;
}

- (void)invalidate {
    [self.spinner stopAnimation:nil];
    [self.popover close];
    self.popover.contentViewController = nil;
    [NSStatusBar.systemStatusBar removeStatusItem:self.item];
}

- (void)update:(NSDictionary *)payload {
    self.snapshot = payload[@"menu"];
    NSStatusBarButton *button = self.item.button;
    button.toolTip = payload[@"summary"];
    [button setAccessibilityLabel:button.toolTip];
    NSInteger count = [self.snapshot[@"pending"] count];
    BOOL working = [self.snapshot[@"running"] count] > 0;
    NSNumber *progress = payload[@"progress"] == NSNull.null ? nil : payload[@"progress"];
    CGFloat badgeWidth = count > 99 ? 30 : count > 9 ? 22 : 16;
    CGFloat width = 18 + (working ? 20 : 0) + (count ? 6 + badgeWidth : 0);
    NSImage *image =
        [NSImage imageWithSize:NSMakeSize(width, 16)
                       flipped:YES
                drawingHandler:^BOOL(__unused NSRect bounds) {
                    [logo() drawInRect:NSMakeRect(0, 0, 18, 16)];
                    if (progress)
                        ring(NSMakePoint(31, 8), 6.5, progress.doubleValue / 100., NSColor.blackColor);
                    return YES;
                }];
    image.template = YES;
    button.image = image;
    self.item.length = width + 14;
    CGFloat x = NSMidX(button.bounds) - width / 2, y = NSMidY(button.bounds) - 8;
    self.badge.frame = NSMakeRect(x + width - badgeWidth, y, badgeWidth, 16);
    self.badge.count = count;
    self.badge.hidden = count == 0;
    self.badge.needsDisplay = YES;
    self.spinner.frame = NSMakeRect(x + 23, y, 16, 16);
    self.spinner.hidden = !working || progress != nil;
    if (self.spinner.hidden)
        [self.spinner stopAnimation:nil];
    else
        [self.spinner startAnimation:nil];
    if (self.popover.shown)
        [self rebuild];
}

- (void)toggle:(id)sender {
    if (self.popover.shown) {
        [self.popover close];
        return;
    }
    [self rebuild];
    NSStatusBarButton *button = self.item.button;
    [self.popover showRelativeToRect:button.bounds ofView:button preferredEdge:NSRectEdgeMinY];
    [self.view.window makeFirstResponder:self];
}

- (BOOL)acceptsFirstResponder {
    return YES;
}
- (void)cancelOperation:(id)sender {
    [self.popover close];
}
- (void)keyDown:(NSEvent *)event {
    NSInteger n = self.rows.count;
    NSInteger index = [self.rows indexOfObjectIdenticalTo:(id)self.view.window.firstResponder];
    switch (event.keyCode) {
    case 53:
        [self.popover close];
        return;
    case 36:
    case 76:
    case 49:
        if (index != NSNotFound)
            [self choose:self.rows[index]];
        return;
    case 125:
    case 126:
    case 48: {
        BOOL back =
            event.keyCode == 126 || (event.keyCode == 48 && (event.modifierFlags & NSEventModifierFlagShift));
        index = index == NSNotFound ? (back ? n - 1 : 0) : (index + n + (back ? -1 : 1)) % n;
        RMuxAgentRow *row = self.rows[index];
        [self.view.window makeFirstResponder:row];
        [row scrollRectToVisible:row.bounds];
        return;
    }
    default:
        [super keyDown:event];
    }
}

- (void)choose:(RMuxAgentRow *)row {
    [self.popover close];
    self.pick(row.identifierValue);
}

- (RMuxAgentRow *)row:(NSString *)title at:(CGFloat)y height:(CGFloat)h in:(NSView *)parent {
    RMuxAgentRow *row = [[RMuxAgentRow alloc] initWithFrame:NSMakeRect(8, y, Width - 16, h)];
    row.title = title;
    row.bordered = NO;
    row.target = self;
    row.action = @selector(choose:);
    row.tint = NSColor.secondaryLabelColor;
    [parent addSubview:row];
    [self.rows addObject:row];
    return row;
}

- (void)label:(NSString *)value at:(CGFloat)y color:(NSColor *)color in:(NSView *)parent {
    NSTextField *label = [NSTextField labelWithString:value];
    label.font = [NSFont systemFontOfSize:12 weight:NSFontWeightSemibold];
    label.textColor = color;
    label.frame = NSMakeRect(18, y, Width - 36, 18);
    [parent addSubview:label];
}

- (void)rebuild {
    NSResponder *focus = self.view.window.firstResponder;
    RMuxAgentRow *old = [focus isKindOfClass:RMuxAgentRow.class] ? (id)focus : nil;
    CGFloat offset = self.popover.shown ? NSMinY(self.scroll.contentView.bounds) : 0;
    self.view.subviews = @[];
    self.rows = [NSMutableArray array];
    RMuxList *list = [RMuxList new];
    CGFloat y = 0;
    NSArray *groups = @[ @"pending", @"running", @"done" ];
    NSArray *titles = @[ @"Needs attention", @"Working", @"Completed" ];
    NSArray *colors = @[ NSColor.systemOrangeColor, NSColor.systemBlueColor, NSColor.systemGreenColor ];
    for (NSUInteger i = 0; i < groups.count; i++) {
        NSArray *items = self.snapshot[groups[i]];
        if (!items.count)
            continue;
        [self label:[NSString stringWithFormat:@"%@  %lu", titles[i], (unsigned long)items.count]
                 at:y + 9
              color:i == 0 ? colors[i] : NSColor.secondaryLabelColor
                 in:list];
        y += 29;
        for (NSDictionary *entry in items) {
            RMuxAgentRow *row = [self row:entry[@"workspace"] at:y height:48 in:list];
            row.identifierValue = [entry[@"id"] unsignedLongLongValue];
            row.detail = entry[@"detail"];
            row.status = entry[@"status"];
            row.tint = colors[i];
            row.symbol = i == 2                             ? @"checkmark.circle"
                         : i == 1                           ? @"clock"
                         : [row.status isEqual:@"Question"] ? @"questionmark.circle"
                                                            : @"exclamationmark.circle";
            if (i == 1 && entry[@"progress"] != NSNull.null) {
                row.percent = entry[@"progress"];
                row.status = [NSString stringWithFormat:@"%@%%", row.percent];
            }
            row.toolTip = [@[ row.title, row.detail, row.status ] componentsJoinedByString:@" · "];
            [row setAccessibilityLabel:row.toolTip];
            y += 48;
        }
    }
    NSInteger idle = [self.snapshot[@"idle"] integerValue];
    if (idle || !y) {
        [self label:idle ? [NSString stringWithFormat:@"%ld idle", (long)idle] : @"No active reports"
                 at:y + 10
              color:NSColor.secondaryLabelColor
                 in:list];
        y += 36;
    }
    CGFloat limit = MIN(420, MAX(96, NSHeight(self.item.button.window.screen.visibleFrame) - 200));
    CGFloat height = MIN(y + 6, limit);
    self.view.frame = NSMakeRect(0, 0, Width, height + 130);
    NSImageView *brand = [NSImageView imageViewWithImage:logo()];
    brand.frame = NSMakeRect(18, 14, 18, 16);
    [self.view addSubview:brand];
    NSTextField *heading = [NSTextField labelWithString:@"rmux Agents"];
    heading.font = [NSFont boldSystemFontOfSize:16];
    heading.frame = NSMakeRect(44, 11, 190, 22);
    [self.view addSubview:heading];
    [self label:@"All windows" at:14 color:NSColor.secondaryLabelColor in:self.view];
    NSTextField *scope = self.view.subviews.lastObject;
    scope.alignment = NSTextAlignmentRight;
    self.scroll = [[NSScrollView alloc] initWithFrame:NSMakeRect(0, 44, Width, height)];
    self.scroll.drawsBackground = NO;
    self.scroll.hasVerticalScroller = YES;
    self.scroll.scrollerStyle = NSScrollerStyleOverlay;
    list.frame = NSMakeRect(0, 0, Width, y + 6);
    self.scroll.documentView = list;
    [self.view addSubview:self.scroll];
    [self.scroll.contentView scrollToPoint:NSMakePoint(0, MIN(offset, y + 6 - height))];
    for (NSNumber *pos in @[ @43, @(44 + height) ]) {
        NSBox *line = [NSBox new];
        line.boxType = NSBoxSeparator;
        line.frame = NSMakeRect(16, pos.doubleValue, Width - 32, 1);
        [self.view addSubview:line];
    }
    for (int i = 0; i < 2; i++) {
        RMuxAgentRow *row = [self row:i ? @"Mission Control" : @"Open Agents"
                                   at:50 + height + 36 * i
                               height:36
                                   in:self.view];
        row.identifierValue = i ? UINT64_MAX : 0;
        row.symbol = i ? @"rectangle.split.2x1" : @"square.grid.2x2";
        id key = self.snapshot[i ? @"mission_key" : @"agents_key"];
        if ([key isKindOfClass:NSString.class])
            row.key = key;
    }
    self.popover.contentSize = self.view.frame.size;
    if (old) {
        [self.view.window makeFirstResponder:self];
        for (RMuxAgentRow *row in self.rows) {
            if (row.identifierValue == old.identifierValue)
                [self.view.window makeFirstResponder:row];
        }
    }
}
@end

// Ownership crosses the FFI boundary once in each direction. ARC manages
// all AppKit references, including the deliberate controller/popover cycle.
void *rmux_menu_create(RMuxPick pick) {
    RMuxActivity *activity = [RMuxActivity new];
    activity.pick = pick;
    return (__bridge_retained void *)activity;
}
void rmux_menu_update(void *ptr, const void *bytes, size_t len) {
    RMuxActivity *activity = (__bridge RMuxActivity *)ptr;
    NSDictionary *data = [NSJSONSerialization JSONObjectWithData:[NSData dataWithBytes:bytes length:len]
                                                         options:0
                                                           error:nil];
    if (data)
        [activity update:data];
}
void rmux_menu_destroy(void *ptr) {
    RMuxActivity *activity = (__bridge_transfer RMuxActivity *)ptr;
    [activity invalidate];
}
