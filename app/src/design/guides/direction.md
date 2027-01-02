# Invent the look
For a new page, section or theme that has no look to follow yet.

1. Classify the visual archetype first: **Flagship Editorial** (high-contrast serif/grotesque, breathing whitespace), **Precision Dark Workbench** (pure neutral dark luminance ladder, crisp hairlines), **Architectural Grid** (structured rails, modular rhythm), **Hardware / Spatial** (edge-to-edge un-dimmed product photography), or **Tactile Stage** (material texture, warm craft).
2. Write one sentence: who opens this, what they came for, and the one picture in their head after they leave. If that sentence fits ten other products, sharpen it.
3. Match the category's native vocabulary — never borrow SaaS hero tropes for other categories:
   - **Portfolio / personal:** quiet personal intro at reading scale + strong project imagery, not a giant billboard or campaign CTA.
   - **SaaS / product:** bold H1 + crisp 1-sentence value prop + real product screen/mockup + 1 primary action.
   - **Editorial / blog:** typography and reading rhythm first, clear article hierarchy.
   - **E-commerce:** edge-to-edge un-dimmed product imagery with name and price, zero boxed SaaS cards.
   - **App / mobile:** real working data, bottom-half thumb reach, real generated maps/photos via `media_generate` — never crude vector fakes.
4. Choose one loud thing (type scale, un-dimmed photograph, color, shape, or negative space). Everything else stays quiet so it can be heard.
5. Choose how full it is (bare, calm, rich, dense). Density materially changes section count, scale, and spacing — minimal means fewer modules, never filler stat strips or badges.
6. Name the type, two or three neutrals with clean luminance steps, concentric radius (`inner = max(0, outer - pad)`), and one accent. Say where the accent goes and where it never goes.
7. Draw the first screen only, strictly inside its frame bounds, and look with `canvas_view`. If it looks generic or anything overflows, fix it before drawing the rest.

Ask only when an unresolved visual choice would materially change the canvas: one round, at most three concrete choices with your pick first. Never ask what you can already see. Never use generic names like "Acme" or "Northline".

When a section is weak, take it out before you add another. Two screens with an idea beat eight without one.

Themes: change the ground, the text color, the type and the picture treatment together. Swapping the accent is not a new theme.
