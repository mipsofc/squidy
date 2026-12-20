# Design language
- Feel — Spacious, dark and with a collapsible chat sidebar.
- Surface — Separate the composer and user messages with flat fills.
- Shape — Use 16px corners, 8px for tiny controls and circles for status dots.
- Colour — Use neutral charcoal #202020, sidebar #161616, layer #303030, hover #383838, ink #fafafa and secondary #b0b0b0. White marks the squid and main action.
- Type — Bundled DM Sans Variable for its open shapes, 16px regular body, 14px controls, 36px bold heading.
- Motion — Fade in 180ms, ease-out for hover, 50–60ms with reduced motion.
- Signature — A white squid and fully filled symbols.
- Never add decorative gradients, card borders or taglines.

Use the CSS tokens in src/style.css. Space elements in 4, 8, 12, 16, 24 and 32px steps. Keep the reading column within 760px. Scroll masks are the only gradient exception. Enter sends, Shift+Enter adds a line. Right-click a message to copy it or a chat for actions. Slide the 258px sidebar over 220ms. Use a drawer below 790px.

