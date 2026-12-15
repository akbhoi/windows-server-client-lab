# Design system

Lab Manager, the Lab Client and the phone site share one look, taken from the Google Stitch
design system "Lab Manager": primary #2563EB, neutral #64748B and 8 px corners, light only.

- **Tokens** (colours, type scale, spacing, radii, control height) live in `src/theme.rs`.
  `src/kit.rs` adds the tokens the new screens need: `OFF`, `SCRIM`, `CLIENT_BACKDROP`,
  `AMBER_HOVER`, `DISPLAY` (32), `XL` (40) and `CLIENT_CONTROL_HEIGHT` (48).
- **Components**: the older ones are in `src/theme.rs`, and the ones for exam, practical,
  dialogs and the Lab Client are in `src/kit.rs`. Pages use these functions and never set
  their own colours or sizes.
- **Test UI**: `cargo run --example ui_gallery` shows every token and component, plus sample
  screens built only from them: the Practical page with its right-click menu and toasts, the
  Start exam mode and Delete dialogs, and the Lab Client check-in and resume cards. It runs
  no PowerShell and needs no administrator rights. Set `LAB_GALLERY_PAGE=0..6` to open a page
  directly.

## Rules

- Each card has one blue (primary) button. Every other action on it is secondary (white).
- Red marks actions that delete, restart or open up the lab. It is outlined on the page and
  filled only as the final click in the confirming dialog (`kit::Dialog` with
  `DialogKind::Danger`).
- Amber is used only for exam mode (`kit::exam_button`, `DialogKind::Exam`).
- The riskiest actions need a typed word: DELETE, START or OFF (`Dialog::require_word`).
- Text reaches a 4.5:1 contrast on its background. `kit::tests::button_text_is_readable`
  checks the filled buttons, the tone boxes and the grey chips.
- Lab Client screens use 48 px buttons and 32 px headings, because students sit further back.

## Stitch screens

The Stitch project "Lab Manager – school computer lab admin" holds 46 reference screens:
20 server pages, 9 dialogs plus the PC menu and toasts, 5 Lab Client screens and 12 phone
screens. When a component and a Stitch screen disagree, the component wins and the screen
gets updated.
