# Match a picture, a page or a screenshot
1. Make ONLY the exact number of frames the user asked for (if they asked for one page or one screen, build ONE frame — never add extra unrequested artboards).
2. Look at the whole first: frame size, whitespace ratio, light/ground texture, and where the focal center sits. Keep generous breathing room around the central title and copy so floating objects/stickers NEVER collide with or cover text.
3. Measure in ratios: the title height, spacing, and negative space. Match the reference's exact typographic mood (e.g. tall condensed serif in ink blue vs heavy sans) before tweaking details.
4. Draw from big to small: frame and atmospheric ground, then center typography, then surrounding objects/photos with soft contact drop shadows (`shadow=0,12,24,#000000,0.22`) so floating items feel tactile, not flat.
5. Take colors directly from the picture. Name the ground, ink, quiet text, and accent before filling anything.
6. Keep real layers: words stay text, cards/polaroids/film strips stay clipped frames (rotated frames now rotate all children cleanly together), shapes stay vectors, photos come from `media_generate`.
7. Look at both side by side with `canvas_view`. Write the three biggest differences (spacing, overlap, font tone, lighting/shadows), fix them in one clean pass, and verify again.
