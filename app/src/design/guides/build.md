# Turn a design into code
You got a design as a short list of layers. It is exact, so build from it and do not invent.

1. Read the project first: its framework, its components, its colors and spacing. Use what exists and add only what is missing.
2. Put the colors and text sizes at the top of the spec into the project's own variables, then use the names.
3. A line is a layer, and two more spaces mean it is inside. `row` and `col` are flex with `gap` and `pad`, `hug` fits the content, `grow` is flex 1, `wrap` wraps. `@x,y` without `row` or `col` is free placement: use grid or a few offsets, not a page full of absolute boxes.
4. Widths of desktop frames are a maximum, not a size. Center with side margins, and stack at 720 px unless the design has a phone frame. If it has one, follow it.
5. Words go in as written. Names of layers tell you the tag: Header, Nav, Button, Price, Footer. Buttons are buttons and links are links.
6. Pictures are files next to the spec. Copy them into the project. Layers with an effect have a ready picture too.
7. Glass: `backdrop-filter: blur() saturate()`, a fill at low opacity and a light line at the top edge. `Fading blur` is the same with a gradient mask.
8. `motion` names are small: fade_in, slide_up, hover_lift. Keep them under 600 ms and turn them off for people who ask for less motion.
9. Open the result, put it beside the design at the same width, and fix what differs: left edges, line breaks, gaps, then color.
