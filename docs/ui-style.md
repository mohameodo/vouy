# Vouy UI rules

The owner's taste, in their own words, is in `.claude/skills/vouy-taste/SKILL.md`. Load that skill before you design or change anything they will see.

The main chat is the reference. Every page, panel, menu and pop-up looks and behaves like it. Read this before you add or change any UI in `app/src`, and open the main chat next to your page when you check it.

`cargo test style_tests` checks the parts a machine can check.

## Reuse before you draw

Use the shared pieces. Do not write a second version of one.

| You need | Use |
| --- | --- |
| An icon button | `ui::icon_button` |
| An icon button in a title bar | `ui::title_button` |
| A text button | `ui::button` (one primary at most) |
| A choice that opens a menu | `ui::chip` |
| A menu row, a menu heading | `ui::menu_item`, `ui::menu_title` |
| A pop-up row with an icon, a tag or a detail | `ui::popover_row` |
| A small label, such as a model or a count | `ui::pill` |
| A text field | `ui::field` |
| A switch | `ui::toggle` |
| A chat of any kind | the main chat's transcript, message box and permission card |
| Something that opens | `ui::appear` |

If the shared piece is missing something, change the shared piece.

## Shape

- Message box: radius 24. Message bubble: 20, with 14 by 8 padding. Card: 14 to 16. Menu: 12 to 16 with 5 padding. Menu row: 10. Icon button: 9. Text button and chip: fully round.
- A shape inside another uses the outer radius minus the padding.
- On a grey panel in a light theme, the message box and the fields are white: `t.on_panel()`.
- No outlines, no shadows, no glow. A surface stands out by its fill alone.
- No boxes inside boxes, and no bar that only holds buttons.
- The page floats inside the window with `theme::PANEL_GAP` around it. Its radius is the window's radius minus that gap. A maximized window has no gap. Use `theme::panel_gap()` where a size depends on it.

## Controls

- A slider is a thin, quiet bar. Its knob shows only while the pointer is over it or dragging.
- A number is a field: drag it, click to type, Shift for tens, Option for tenths. A double click on its label puts the usual value back.
- A color swatch is a soft square with its value beside it as text you can edit. Never a row of round dots.
- A color opens from its swatch: one square for shade, one strip for hue. Never a stack of rainbow strips that is always there.
- The floating bar on a canvas is a full pill, and so is everything in it.
- A chosen tool has a soft `selected` fill. In a title bar it has the corners of an icon button. Never a solid black or white circle.
- Icons in one bar have one size and one line weight. No dotted or decorative glyphs.
- Vouy is called Vouy. Never "Agent", "AI" or "assistant" in a tab, a button or a tooltip.
- A panel with many settings is split with `design_part`. What is used often starts open, the rest starts folded, and Vouy remembers the folds.
- Everything a person can point at answers a right click: `on_right_click` with rows from `right_menu.rs`. A text field has its own menu.
- A design handed on is a card with its picture and name, never a path in the message.
- A name on the canvas is a handle: a click selects, a double click renames.

## Content

- A row has an icon, a name, a quiet detail and something useful at the right: a time, a count, a model.
- An empty page offers something to do. Never a lone sentence in a blank space.
- Vouy's steps have no line beside them, each has a 16 px icon. The verb is `muted`, the thing it acts on is `text` or `info`. Details open into one soft card.

## Color

- Colors come from `Theme` only, so all themes work. Page `canvas`, message box `composer`, bubble `bubble`, field `field`, menu `menu`, hover `hover`, selected `selected`.
- Text: `text` for what matters, `soft` for icons and secondary text, `muted` for details, `faint` for hints.
- `accent` only on the one main action. `danger` and `good` only for their meaning: removed and added lines, failed and done.
- `info` is the blue for links, commands and what is live.
- Step icons take `theme.step("read")`, `edit`, `run`, `web`, `agent` or `think`. For a soft fill behind one, use the same color at 0.12 opacity. Nothing else gets these colors.
- Every text color must reach 4.5 to 1 on the page and on menus. `cargo test text_can_be_read` checks all themes.
- On the see-through sidebar, take colors from `theme::sidebar_palette`. The system material does the blur, so never paint a solid fill over it.

## Type

- Geist for the interface, Geist Mono for code and commands.
- Messages 14 on a 21 line. Rows and buttons 13. Details 12 to 12.5. Never under 11.
- Medium for titles, regular for the rest. No capitals-only labels.

## Size and space

- Title bar 52. Icon button 28, or 24 under a message. Text button 30. Menu row 28. Field 36.
- The chat column is centered and keeps the main chat's width on every chat.
- The chat fades out under the title bar and above the message box with `ui::fade`, softly and never as a solid bar.

## Icons

- Tabler icons (MIT, in `app/assets/licenses`): 24 grid, 1.6 line, round ends. New ones come from the same set, with the line set to 1.6.
- Outlined. Filled only when the thing is active, in a file ending in `-active`. No sparkles.
- An icon button has no fill until the pointer is over it.
- Vouy is always the real furry render, never a flat drawing.

## Mouse and keyboard, on every system

- What appears on hover must stay while the pointer is on it. Put it inside the hovered row with `.invisible().group_hover(...)`, and never give it `.occlude()`: on Windows that ends the row's hover and the button vanishes.
- `.occlude()` is for menus, pop-ups and buttons in a title bar. On Windows a button in a title bar without it drags the window instead of clicking.
- Leave the top right corner free on Windows and Linux. The window buttons are there.
- Escape closes what opened last. Every action also works from the keyboard.

## Movement

- Under 300 ms, smooth, no shaking and no bouncing. Only opacity and position move.
- Nothing may jump when it loads, changes weight or gets a scrollbar.

- Work that Vouy does is seen as it happens: layers arrive one after another, light runs over what is being made. Nothing blocks the person meanwhile.
- A light or shimmer runs at one speed, has no edge, and never starts over.

## Words

- Short and plain. Say what the button does. No em dashes, no slogans, no labels above headings.
- Every text goes through `tr()` and into all files in `app/assets/locales`.
- A permission card always shows exactly what will run or change.

## Before you finish

1. Look at the page next to the main chat, in a dark theme and a light one.
2. Make the window narrow, then short. Nothing overlaps or gets cut.
3. Move the pointer onto everything that shows on hover, and click it.
4. Run `cargo test`.
5. Say which build is open on the computer, and check it by its process before you say it is installed.

## Design skills

- They live once, in `app/src/design/guides`. The design chat and the main chat read them with `canvas_guide`, and `bundled_skills.rs` puts the same files in `~/.vouy/skills` for the crew and for terminal agents. Change them there, never in a copy.
- `draw` is the short form for making and reading layers. A new field on a layer needs its place in `sketch.rs` too.
- A design is handed on as the spec from `design/handoff.rs`, never as raw JSON.
- Effects are written once in `effects/all.txt`. `pixels.rs` paints them in the app and on the web, so run `web/effects/build.sh` after you change it.

## Code

- Write no comments in new code. Good names say it. Never leave a note to the reader in the code.
