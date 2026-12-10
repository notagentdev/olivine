# gpui 0.2.2 in Olivine

gpui changes between versions. What is written here was checked against the 0.2.2 source; anything else, check yourself before you use it:

`~/.cargo/registry/src/index.crates.io-*/gpui-0.2.2/src/` and `…/examples/`

`grep -n "pub fn <name>" -r <that src dir>` answers most questions faster than guessing.

## Patterns that compile in this repo

| Need | Where to copy it from |
|---|---|
| Start the app, open a window | `crates/olivin/src/main.rs` |
| A view (`Render`), clickable element, `cx.listener`, switching child views | `crates/olivin/src/main.rs` |
| Focus handle, `Focusable`, `EventEmitter` | `crates/olivin-graph-view/src/lib.rs` |
| Custom drawing with `canvas`, `paint_quad`, `paint_path` | `crates/olivin-graph-view/src/lib.rs` |
| Redraw every frame only while something moves | `crates/olivin-graph-view/src/lib.rs` (`request_animation_frame`) |
| Theme colours, `Vec2` ↔ `Point<Pixels>` | `crates/olivin-ui/src/lib.rs` |

## Facts worth knowing

**Views.** A view is a struct implementing `Render`; `render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement`. Create one with `cx.new(|cx| View::new(cx))`, which gives an `Entity<View>`. After changing state call `cx.notify()`, or nothing redraws. Tell other views with `cx.emit(Event)` (needs `impl EventEmitter<Event> for View {}`); listen with `cx.subscribe(&entity, |this, emitter, event, cx| …).detach()`.

**Event handlers** on a `div()`: `on_mouse_down(MouseButton::Left, cx.listener(|this, event: &MouseDownEvent, window, cx| …))`, `on_mouse_up`, `on_mouse_up_out` (released outside the element: needed to end a drag reliably), `on_mouse_move`, `on_scroll_wheel`. `on_click` and `hover` need `.id("…")` first.

**Event positions are window coordinates**, not element coordinates. A `canvas` knows its `bounds` only while painting, so keep them where the handlers can read them, e.g. an `Rc<Cell<Bounds<Pixels>>>` owned by the view and written in the paint closure. View position = `event.position - bounds.origin`.

**Scrolling.** `ScrollWheelEvent { position, delta, modifiers, touch_phase }`; `delta` is `ScrollDelta::Pixels(point)` from trackpads and `ScrollDelta::Lines(point)` from wheels. `delta.pixel_delta(line_height)` gives pixels for both.

**`canvas(prepaint, paint)`**: `prepaint: FnOnce(Bounds<Pixels>, &mut Window, &mut App) -> T`, `paint: FnOnce(Bounds<Pixels>, T, &mut Window, &mut App)`. Both closures are `'static`: move clones or `Arc`s in, not references to `self`. Give it a size (`.size_full()`).

**Quads** are drawn instanced and are cheap in the thousands: `window.paint_quad(quad(bounds, corner_radius, fill, border_width, border_color, BorderStyle::default()))`. A square quad with corner radius = half its size is a circle. `gpui::fill(bounds, color)` is the short form for a plain rectangle.

**Paths** are expensive per path, cheap per triangle. Draw many lines as **one** `Path`, not one path per line.
- `PathBuilder::stroke(px(w))` + `move_to`/`line_to`/`curve_to`/`cubic_bezier_to` + `.build()` runs a tessellator with **16-bit indices: a path with more than about 16,000 line segments fails to build.** Fine for a handful of curves, wrong for a graph.
- For bulk geometry build the triangles yourself: `Path::new(first_point)` then `path.push_triangle((a, b, c), (point(0., 1.), point(0., 1.), point(0., 1.)))` per triangle. No limit, no tessellator. A line is two triangles. See `paint_graph`.
- `window.paint_path(path, color)`. One colour per path, so batch by colour.

**Text you paint yourself.** `window.text_system().shape_line(text.into(), font_size, &[TextRun { len: text.len(), font: window.text_style().font(), color, background_color: None, underline: None, strikethrough: None }], None)` gives a `ShapedLine`; `line.paint(origin, line_height, window, cx)` draws it and returns a `Result`. The text must not contain `\n`. Shaping is the expensive part: shape once, keep the `ShapedLine`, paint it every frame. `shape_text(text, font_size, runs, Some(wrap_width), None)` gives wrapped lines (`WrappedLine`) with `position_for_index` / `closest_index_for_position` for cursors. `examples/input.rs` is a complete single-line text field including IME (`EntityInputHandler`), selection and clipboard; `examples/text_wrapper.rs` and `examples/text_layout.rs` show wrapping.

**Keys.** `actions!(namespace, [Save, Undo]);` then at startup `cx.bind_keys([KeyBinding::new("secondary-s", Save, Some("Editor"))])`, and on the element `.key_context("Editor").track_focus(&self.focus_handle).on_action(cx.listener(Self::save))`. The element must have focus (`window.focus(&self.focus_handle)` on mouse down). `secondary` is Cmd on macOS and Ctrl elsewhere. `KeyBinding::new` panics on a context string it cannot parse: keep contexts to a single identifier.

**Animation.** `window.request_animation_frame()` inside `render` asks for one more frame. Call it only while something is moving; a view that calls it unconditionally burns a core forever.

**Background work.** `cx.spawn(async move |this, cx| { … })` runs on the main thread and can await; `cx.background_executor().spawn(async move { … })` runs off it. `this` is a `WeakEntity`: `this.update(cx, |view, cx| …)` returns a `Result` because the view may be gone; handle it with `.ok()` or `?`, never `unwrap`.

**File dialogs.** `cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: None })` returns a receiver to await.

**Panics hide in gpui calls too.** `cx.global::<T>()` panics if the global is missing; use `cx.try_global::<T>()`. `Entity::read`/`update` on the entity that is currently being updated panics; do not re-enter the view you are in.

**A window that is not visible draws no frames.** gpui stops its display link while the window is fully covered or on another desktop, and starts it again when it shows. A run that prints no `olivin perf:` line had a hidden window; it is not a measurement and not a bug. The first frame is still painted, so a panic in a paint path shows either way.

**SVG text to a picture.** `App::svg_renderer()` and `SvgRenderer::render_pixmap` are `pub`, but their module is private and `gpui.rs` does not export it (`use svg_renderer::*;`), so another crate cannot name `SvgSize` and cannot call them. Render the SVG with `resvg` 0.45.1, the version `Cargo.lock` holds through gpui, and build the `RenderImage` from the pixmap as `src/elements/img.rs` of gpui does. `img()` takes SVG bytes and draws them in colour, when an element can be used.

## Headless UI tests

gpui has a test platform: a window that exists only in memory, with simulated mouse and keyboard and a clock the test moves by hand. It is behind the feature `test-support`. `crates/olivin-graph-view/src/lib.rs` (`mod ui_tests`) is the worked example; copy from it. What was learned there:

1. In the crate's `Cargo.toml`: `[dev-dependencies] gpui = { workspace = true, features = ["test-support"] }`. A test is `#[gpui::test] fn name(cx: &mut TestAppContext)`, inside a `#[cfg(test)] mod` of the crate so it can read private fields.
2. `cx.add_window_view(|_, cx| View::new(cx))` gives `(Entity<V>, &mut VisualTestContext)`. Call `cx.simulate_resize(size(px(800.), px(600.)))`: the test window is 1920 × 1080 and a view's bounds follow the window, not the size given to `draw`.
3. Draw with `cx.draw(point(px(0.), px(0.)), size(px(800.), px(600.)), |_, _| AnyView::from(view.clone()))`. It must be an `AnyView`: an `Entity` drawn directly is outside the rendered-view stack and `window.request_animation_frame()` then panics.
4. Draw once before any input: hitboxes and mouse listeners exist only after a frame. Then `simulate_mouse_down` / `simulate_mouse_move` / `simulate_mouse_up`, `simulate_click`, `simulate_keystrokes`, `simulate_input`, `simulate_event(ScrollWheelEvent { delta: ScrollDelta::Pixels(..), .. })`. With the view at the origin, window coordinates are view coordinates.
5. Read state with `view.read_with(cx, |view, _| view.field)`. Capture events with `cx.update(|app| app.subscribe(&view, |_, event: &Event, _| …).detach())`.
6. Timers fire when the test moves the clock: `cx.executor().advance_clock(duration)`, then `cx.run_until_parked()`. No `sleep`, except to wait for a real thread (the layout thread, with a deadline).
7. Compute click positions from the view's own state (its camera, its layout constants), not from hard-coded pixels.
8. The test window draws no frames by itself and ignores animation requests: draw every frame you care about, and assert "needs another frame" on the predicate the render path uses (`GraphView::animating`).
9. Caches survive frames, and the window drew frames while it opened: a test that asserts "nothing was shaped in this frame" must clear the cache first.
10. `draw` returns no image: tests prove behaviour and that painting does not panic, not colours.

11. Keys and typed text reach a view only while its focus handle is focused and a frame has been drawn since: click the view (or `window.focus`), draw, then `simulate_keystrokes` / `simulate_input`. Input before that is dropped without an error.
12. `simulate_keystrokes("secondary-shift-z")` and the like work as written. `Modifiers::secondary_key()` is the modifier for a `secondary`-click. `simulate_click` is always a single click: a double-click is a raw `MouseDownEvent { click_count: 2, .. }` followed by its `MouseUpEvent`.
13. `VisualTestContext::draw` leaves the window dirty, and the frame the window then draws by itself registers the same listeners again: a mouse event can arrive twice. Call `window.refresh()` after `draw` in the test's paint helper (see `crates/olivin-whiteboard/src/ui_tests.rs`), or assert only what is the same after one or two deliveries.
14. To click an element of a view built from `div`s, give it a `debug_selector` and ask `cx.debug_bounds("name")` for its bounds (see `named` in `crates/olivin/src/lib.rs`).
15. A parent that uses `track_focus` takes the focus on every press inside it. A child that focuses something else in its own mouse-down handler must call `window.prevent_default()`, or the parent takes the focus back in the same press.
16. gpui never clears its debug bounds (`Frame::clear` in `src/window.rs` leaves them out) and a window draws into two frames in turn. The bounds of an element that is no longer drawn stay known as soon as it was drawn into both frames, so `cx.debug_bounds("name").is_none()` holds or fails with the count of the frames drawn before, and one more `cx.notify()` anywhere (a background task that ends) turns such a test red. Prove that an element is gone by the state of the view or by the room the layout gives to its neighbours; prove that it is there by bounds that changed, not by bounds that exist.

After every step of a test, draw, so every paint path runs: a panic while painting must fail a test, not the first frame on a user's screen.

## Running a window while you work

The user is working on this machine. A window that pops up and takes focus interrupts them. If you must run something with a window to check it, make it close itself after a few seconds, do not call `cx.activate(true)` in examples, and do it rarely. Prefer tests and printed measurements.

## Themes and icons

Measured while building `olivin-ui` (see `crates/olivin-ui/src/` and its `gallery` example):

- **An icon is an SVG from the app's assets.** `olivin_ui::icon(IconName::Search)` is `svg().path("icons/search.svg")`; it draws only if the app was started with `Application::new().with_assets(olivin_ui::Assets)`. In a headless test there are no assets: the element is laid out and can be clicked, it just has no picture.
- **An SVG takes its colour from its own `text_color`**, read when it is painted; a hover style on a parent does not reach it. To recolour an icon while its button is hovered, the button gets `.group("name")` and the icon `.group_hover("name", |style| style.text_color(…))`. `olivin_ui::icon_button` does this; an icon you colour yourself keeps your colour.
- **`.line_height(…)` takes a length, not a factor.** Turn the factors of `olivin-ui` into pixels first: `px(f32::from(FONT_TEXT) * LINE_HEIGHT_TEXT)`.
- **The theme can change while the app runs.** `olivin_ui::set_theme_mode` replaces the `Theme` global and refreshes every window. Read `theme(cx)` in `render` or `paint` each time; a colour kept in a field or a cache from an earlier frame goes stale.
