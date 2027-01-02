# Apps and dashboards
Design the screen people use every day, with work already in it, not an empty first visit.

Decide the one question this screen answers and give that answer the largest number or the widest area. Everything else is quiet.
- Desktop 1440 by 900: side bar 220 to 260, content with one clear primary area, details at the right only if they are needed all the time.
- Phone 390 by 844: status bar 47, title 28 to 34, a tab bar of 3 to 5 at 83 tall. Thumbs reach the lower half, so the main action lives there.
- Rows 36 to 44 tall on desktop, 52 to 64 on phone. Numbers line up at the right in mono or with equal widths.
- Separate with space and neutral luminance steps (`#0A0A0A` -> `#121212` -> `#181818` in dark, `#FFFFFF` -> `#F7F7F7` in light). Lines only inside dense tables. No card in a card, no borders on search bars, no shadows on inputs.
- Never draw fake maps, fake photos, or crude vector scenes: call `media_generate` for real maps, avatars, product photos, and rich media, and clip them cleanly inside their frame with concentric radii (`inner = max(0, outer - pad)`).
- Keep every child strictly inside its frame bounds (zero text or card overflow).
- Draw charts as clean vectors with believable data: a clear peak, a dip with a reason, a marked value.
- Show states: one selected row, one thing in progress, one error that says how to fix it.
- Body text 13 to 14 on desktop, 16 on phone. Two weights are enough.
Make buttons, rows and tabs components and place instances. Dark versions use pure neutral dark surfaces and lift surfaces by lightness, not by shadows.
