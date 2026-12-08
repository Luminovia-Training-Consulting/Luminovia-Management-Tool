# Design QA — operational portal revision

## 2026-12-08 — Shared course detail window

In local Chromium, a fictional lecturer opened the same course from **View course** and from its assigned calendar event. Both entries showed the same dates and description and retained the link to the original offer. At a 1440 px viewport the dialog measured 1152 px and put the timeline beside the description. At a 390 px viewport it measured 360 px and stacked the sections. Neither layout overflowed horizontally. These checks used native Auth, PostgREST and PostgreSQL.

## 2026-12-08 — LMS navigation, course lists and safe handoffs

At 320 px, the LMS section selector and its confirmation occupy approximately 94 px. The previous row of links wrapped to 304 px. Keyboard selection keeps the current view until **Öffnen / Open** is activated. Focus then moves to that section. The 1440 px layout keeps the visible, colour-accented navigation. Teachers and course managers can reach their readiness checklist from this navigation.

Local Chromium with native Auth and PostgreSQL displayed eight rounded course cards with distinct accents in light and dark themes. The 320 and 1440 px views kept their content within the viewport and passed scoped axe checks. Additional Chromium checks covered explicit publication confirmation, returning to a saved draft, exact calendar and exam links, course-editor focus, comma-decimal payment, and retained chat replies. A two-tab update retained the second tab's open appointment editor. A fresh Academy Standard production build showed the authorised course from the catalogue and its direct link.

## 2026-12-08 — Course navigation and keyboard workflows

The activity log keeps page controls above the results and moves focus to the refreshed count. Loading more files points keyboard users to the first newly shown row. Closing a course-card menu with Escape returns focus to its action trigger.

In the course enrolment dialog, the sticky footer fills the dialog width and leaves space for each focused course above it. Course selectors show the scheduled start so runs with an identical title and company can be distinguished. The company exam link stays on the results section before publication and shows released results there when they become available. Returning from a readiness card keeps the LMS view and applied filters.

Twenty-six local Chromium cases verified keyboard behavior and layout at 320, 390 and 1440 pixels in German and English, across light and dark themes. The exercised sections fit their viewports and passed scoped axe checks with fictional course and file projections. Native PostgreSQL separately verifies current access, participation and publication policies.


## 2026-12-08 — Assignment schedule validation

The standalone assignment wizard brings the first invalid start or end field into view and associates it with the relevant message. A schedule conflict focuses the date group. Removing a date returns focus to the start field in the next remaining row, or to the preceding row if the final date was removed. The smallest layout puts start and end on separate lines so the native controls display both date and time.

Six Chromium cases used fictional records at 320, 390 and 1440 px, across German and English and both themes. They verified focus after invalid input and deletion, progress to the next step after correction, and scoped axe checks with zero horizontal overflow.

## 2026-11-17 — Operational portal revision

**Native review completed; full canonical suite pending.**

On17November2026 the UI was inspected in real authenticated Chromium sessions against an owned local Supabase stack. The supplied dashboard/course/jobs/operations images and TODO list guided the review. The missing Codex in-app controller from the earlier attempt was worked around with the installed Playwright Chromium runtime; these are actual application screenshots, not HTML fixtures.

- 52 administrator/lecturer/company route combinations at1440px desktop and390px mobile; no final page JavaScript errors or horizontal overflow.
- 21 actual admin routes passed automated axe WCAG2A/AA/2.1AA checks.
- Main dashboard, jobs, courses, workspace, files, profile/person management, settings, support, communication and knowledge views inspected. Settings/header additionally checked at320/760px and in English/dark mode.
- Native form saves, blocking/reactivation, role changes, permanent deletion of a disposable lecturer, whole-course claim/overlap denial, company review and scoped-membership revocation verified against actual server results.
- Corrected mobile file overflow/filter alignment, blocked-person management dead end, dashboard density/order, header/account navigation, duplicate theme-control IDs and synchronization, stale retired-module links/search results and misleading action labels.

See the complete TODO acceptance mapping. Private rendered evidence is retained in ignored .local/ui-acceptance, .local/design-review, .local/profile-audit and .local/ui-review. Only fictional local data were used. The owned review stack and its data volumes were removed after acceptance.

This establishes the observed UI behaviour and responsive layouts, not pixel-for-pixel equivalence to generated concept images or every possible data-dependent state. The updated all-history canonical browser suite has not completed because its shared QA lock belongs to another checkout.

## Historical review attempt (superseded by native review above)

**Final result: blocked**

## Source and implementation evidence

- Source visual truth: the four user-provided dashboard, course workspace, jobs and operations screenshots attached in the conversation. Their listed local paths under `/home/carinaschoppe/Downloads/` are unavailable from this checkout, so exact pixel dimensions and density could not be inspected here.
- Intended implementation: authenticated Luminovia Portal shell and corresponding dashboard, course, jobs and operations routes in this repository.
- Implementation screenshot: not captured. The local portal is now running and its URL was opened in Codex; the requested Codex in-app browser surface remains unavailable to the controller (`agent is not defined`).
- Viewport, CSS dimensions and device scale: not captured; no source/implementation normalization was possible.
- Intended state: signed-in customer/staff workspace, using each actor's real authorized data and capabilities. Screenshot names and records are illustrative only.

## Comparison evidence

- Full-view comparison: unavailable because the authenticated implementation could not be rendered in the in-app browser.
- Focused regions: unavailable for the same reason; sidebar, page heading, KPI/cards, course workspace, job board and operations hub need review after runtime recovery.
- Typography, spacing, color, image fidelity and application copy: source guidance was read from the supplied images; rendered fidelity has not been evaluated.

## Implemented before visual comparison

- Added the official Luminovia mark and portal label to the shared sidebar.
- Set first-use navigation to expanded labels while preserving saved collapsed preferences.
- Updated shared color tokens, active navigation, workspace spacing, page headings, panels, controls, tables and dashboard metrics to the clean navy/blue/pastel direction.
- Kept screenshot customer names and records out of the application.

## Comparison history

No rendered comparison pass occurred. No P0/P1/P2 findings were recorded from an implementation screenshot, and no visual pass is claimed.

## Blocker and next review

Capture and compare authenticated desktop and mobile screenshots for the four supplied workflow types in the Codex Desktop in-app browser once its controller is available. Fix any P0/P1/P2 issues and repeat the comparison before changing the result to `passed`.

## 2026-11-17 workspace clarity revision — native review

Scope: the reported chat/profile layout problems, notification category controls, Knowledge & Help support navigation, and minimal guest profile/settings/help. This revision does not certify all portal screens. The earlier entries above are historical evidence and remain unchanged.

Source truth: `/tmp/codex-clipboard-b2dbd484-7ecb-41b8-9cf8-a58200ca9270.png` (chat, 2069×1186), `/tmp/codex-clipboard-9d0215ba-f102-4516-9116-98e482b5bbcf.png` (profile action, 2069×1186), `/tmp/codex-clipboard-c7f80684-812a-4e3a-a923-fa8c3871243f.png` (privacy preferences, 1712×1005), and `/tmp/codex-clipboard-ba2eb5af-b066-4028-a0b8-f8f859ac3f3b.png` (349×201 active/archive/lounge fragment). These are screenshots of problems to improve, not desired layouts to copy. Source browser viewport,
device scale, and crop are unknown; exact pixel fidelity is therefore not claimed.

Implementation: authenticated native React application at `http://127.0.0.1:6473`, connected to the isolated local Supabase API62321 with genuine seeded admin and a temporary guest. Only a fictional private room with five authored messages and an own guest were added, then removed. Browser controller was Playwright Chromium because no Codex in-app browser controller was exposed. No fixture HTML or mocked network responses were used.

Evidence directory: `.local/native-review/source/.local/clarity-evidence/`. Repeatable script: `.local/clarity-ui-audit.mjs`. Desktop2069×1186, mobile390×844, dark1440×1000; guest1440×900 and390×900; deviceScaleFactor1. Whole-page PNGs preserve scrollable content; focused screenshots capture actual workspace/privacy regions. Comparison montages fit each original independently inside a labelled1100px region, preserving aspect ratio. They support composition comparison rather than a false pixel
diff across differently cropped screenshots.

### Findings and comparison passes

1. Desktop composition: opened both source and corrected native artifacts together in `desktop-chat-comparison.png` and `desktop-profile-comparison.png`, plus full-page `chat-desktop.png`/`profile-desktop.png` and focused `chat-workspace-desktop.png`/`profile-privacy-desktop.png`. The reported P1 tiny transcript and oversized persistent composer are fixed: optional search/pins/information collapse to one row, the actual transcript measures649px and the composer retains drafts across disclosure
   toggles. The P2 cramped conversation titles are fixed by putting the title/preview across the full row with secondary actions beneath. Active/archive controls have18px separation from the lounge. The P1 huge middle profile action is removed and available in the page header; the two privacy cards share an813px-wide desktop row instead of leaving the right side empty. No further actionable desktop P0/P1/P2 was found in this scope.
2. Responsive and state pass: inspected `mobile-review.png`, actual focused mobile captures, `bell-mobile.png`, `support-mobile.png`, and guest settings/help captures. At390px the chat uses one pane with a303px transcript, reachable send/attachment controls and preserved draft; privacy cards stack without clipping. Six labelled notification categories fit a three-column preview, and the empty finance category explicitly says that no loaded messages match. Full inbox filtering explicitly applies
   only to loaded pages; it does not imply a history-wide server filter. Support is a Knowledge & Help tab, with direct routes preserved. Genuine guest login sees only own profile/settings/help, redirects `/jobs` to `/profile`, and sends no notification, announcement, teaching, qualification, job discovery or deletion RPCs. Only `portal_access` was requested. The subsequent full inbox capture exposed a P2 mobile category-strip clipping issue when a later category received focus. The narrow page
   selector was changed to the same three-column/two-row grid as the preview, with44px minimum target height. The final refreshed native run verified exactlytwo rows, everybutton within the390px viewport, minimum44px targets; `inbox-mobile.png` was recaptured and opened. This finding is closed.
3. Dark pass: native `profile-privacy-dark.png` initially exposed a P2 contrast defect in shared primary buttons: navy text from the existing dark override on the later fixed blue background. Root changed the shared dark primary text to white. The first post-fix attempt correctly detected stale served CSS despite corrected source files. After the owning candidate restart, fresh native screenshots and a computed-color assertion verified white rgb(255,255,255) labels on blue rgb(7,88,232) in all
   three views. The final dark comparison was opened together with the source in `dark-final-comparison.png`; the contrast finding is closed.

### Required fidelity surfaces

- Typography: existing Space Grotesk headings and Inter/system body stack retained; no replacement fonts/assets introduced. Full-width room titles, wrapped body copy and privacy headings are legible in desktop/mobile captures. No claim of identical rasterization to a source with unknown density.
- Spacing/layout: corrected transcript/composer proportions, room title tracks, segmented-control gap and two-column privacy layout verified from actual element bounds. Mobile intentionally stacks privacy forms and uses the single-pane chat navigation.
- Color/tokens: cream/navy, blue actions and mint lounge retain the portal brand. Initial dark primary contrast was a real finding, recorded above and verified fixed after refresh.
- Imagery/assets: official existing shell logo and decorative brand assets retained. This revision adds no generated illustrations or replacement SVG art. Lucide action icons remain genuine interactive controls, with accessible labels preserved.
- Copy/content: DE/EN strings added for disclosures/categories; authored fictional chat messages retain their language. Privacy instructions and mutation/error semantics remain unchanged. Category labels describe bounded loaded data honestly. Finance notifications are recipient-private; the admin's empty finance category is expected, not evidence of another person's invoice access.

### Verification and limits

Native script passed all functional/layout checks for the three admin and two guest viewport states, then removed its own fixtures. Chat transcript heights649/303/463px; privacy813px+813px on2069 desktop and362px stacked on390 mobile. Document width equalled viewport width in the support and guest states; admin pageErrors were empty. Unit evidence includes28 focused chat/offline/shell tests,57 notification/category/navigation tests and92 chat/profile-related tests from the implementation run;
root owns the complete suite evidence. Targeted ESLint and TypeScript build passed.

The final native run exited0, confirmed all six mobile categories visible and dark primary labels white, and removed only its own fictional fixtures. No P0/P1/P2 remains in the reviewed scope. Empty support/invoice states were reviewed; populated finance event delivery/SQL permissions are separate root-owned evidence. This scoped review does not certify all application workflows or pixel-identical reproduction of illustrative mock records.

Final result: passed (scoped chat/profile/notification/support/guest revision; limitations above).
## 2026-11-24 — Company directory spacing

The company detail header separates tags from the course link. The settings and contact import use consistent disclosures, and the contact grid adapts to the available width.

Playwright Chromium passed spacing, overflow, keyboard and scoped axe checks with fictional data at 390, 768 and 1440 px in German and English, each in both themes. The narrow header clearance measured 14 px, the wider clearance measured 24 px, and the import-to-contact gap measured 16 px. Nineteen related component tests, TypeScript, ESLint and Prettier passed.

## 2026-12-06 — Dashboard, courses and delivery workflows

The review used the supplied course-table, fee, notification and progress-ring examples. The implementation uses the existing Luminovia typography, rounded panels and section accents. The desktop course list keeps dates, status, lecturer and actions aligned. A narrow table becomes labelled cards. Secondary actions open in a positioned menu and preserve row height. The course-linked offer flow opens in three steps and saves unfinished input automatically.

Chromium screenshots with fictional data confirmed the dashboard at 390 and 1440 pixels. The settings tile now fits on one line on mobile, the dashboard shows four shortcuts and the teaching-day section opens by default. The dashboard distinguishes agreed compensation from recorded monthly payments. At 320, 390, 1000 and 1440 pixels, the course-table layout fit the viewport and kept the actions menu at 44 pixels.

The isolated browser showed the calendar view controls before its optional tools. The tools use one disclosure and a flat group of actions. In the delivery overview, the course and its teaching day both showed 74 percent for 44.5 confirmed minutes against a 60-minute appointment. The visible explanation states that the percentages apply to the displayed sessions. The preparation rings show the confirmed material status for each teaching day.

## 2026-12-07 — Help, API, forum and support

The review used the existing Luminovia palette and rounded panels. Help places a compact topic filter by the results and uses named topic colours. The troubleshooting view links eligible accounts to their own ticket form. The support queue uses labelled status and priority accents and offers a separate confirmation for ticket assignment. The discussion view has readable status labels and keyboard focus for the accepted answer. The API example and deep links keep the selected operation when switching between the two documentation views.

Chromium checks with fictional records covered 320, 390 and 1440 pixel viewports, German and English, and both themes. They checked text fit, action size, focus, filter reset and the accepted-answer shortcut. The public help browser suite passed all six desktop/mobile cases against the production build, including scoped accessibility checks and the absence of private backend requests. The dashboard checks confirmed multiple upcoming assignments, the teaching day, the four shortcuts and the external billing label on narrow and wide layouts.

The dashboard's additional monthly metric was checked at 320, 390 and 1440 pixels. It showed the scheduled monthly hours, two separate fictional currency amounts and four shortcut links. The teaching day appeared above the longer lists. Its 44-pixel disclosure opened and closed by keyboard. The invoice toolbar kept its filter trigger in place when opening on mobile. Invoice search, filter reset and the empty-results message were checked with keyboard focus and axe.


## 2026-12-07 — Course cards and staffing

Course and learning cards use rounded panels with visible status labels and matching accents. Management keeps a table on desktop and receives compact cards on smaller screens. At 320 pixels, long titles use the full card width on their own row.

The scoped Chromium review rendered seven combinations of German or English, light or dark mode and widths of 320, 390 and 1440 pixels. It verified that cards fit the viewport, status colours remain distinct and the mobile action menu opens and closes by keyboard. Scoped axe checks passed with representative local data.

## 2026-12-07 — Course workspace navigation

The course workspace uses visible, colour-accented groups on desktop and a labelled section selector on mobile. Course-specific links focus the selected section after loading. The schedule, enrolments, participants, classes, course materials, teaching team, class log, exam setup and grading have distinct destinations.

Chromium rendered eight combinations of role, language, light or dark theme, and widths of 320, 390 and 1440 pixels using fictional course responses. Every checked section opened in the viewport with keyboard focus. The examined views fit their containers and passed scoped axe checks. PostgreSQL separately verified course-scoped class log pagination and lecturer, management and company permissions. Academy route tests verified that links to schedule and materials are restored after sign-in.

## 2026-12-07 — LMS role and layout review

The internal LMS uses coloured navigation cards for the course directory, enrolment and assessment tools, course chat and preparation. The active course workspace has a single current item in the shared sidebar. Courses in the same row align their actions. On smaller screens the course navigation wraps and the focused heading stays visible below the sticky controls.

A scoped Chromium sweep used fictional management, admin, lecturer, participant and company projections in German and English, with light and dark themes and widths of 320, 390, 960 and 1440 pixels. It checked course navigation, visible keyboard focus, active-state contrast, horizontal overflow, card alignment and accessibility rules. Business permissions, upload/version states and grade release are checked separately in the component and PostgreSQL suites.

## 2026-12-07 — Grouped LMS navigation and personal attendance

The three LMS groups show the current destination in its section colour. In the compact layout, a single native selector lists the same destinations with the same course selection. Fictional Chromium sessions covered management, administration, teaching, company and learner views. The 320 px admin navigation measured 90 px after the change, down from 471 px. At 1440 px, management could see 16 grouped tools without horizontal overflow. Checks included long German labels, keyboard focus and the accessible name of the selector.

A learner joined the attendance view from the LMS on a Standard course at 320 px and on a Premium course at 390 px. Focus landed on the personal section. The tested view showed the learner’s own status and offered no roster or edit action. Disposable PostgreSQL tests verified the role and company boundaries independently. The authenticated Playwright spec also exercises the LMS entry and the existing import and export journey.

## 2026-12-08 — Keyboard order and course form errors

The mobile toolbar follows the visible order from Home through the notifications, account and More controls to the search field and its submit button. The search field retains its value and focus when the toolbar changes layout. Course validation returns to the first field with an error and expands the description group when it contains that field.

The desktop sidebar's sign-out button and version label have a solid background where the brand artwork crosses the footer. The footer text retains its contrast over the artwork in both themes.

Chromium fixtures exercised the shared toolbar, dashboard, course workspace and course form at 320, 390 and 1440 px in German and English, with light and dark themes. The reviewed views fit their containers and passed scoped axe checks. The archived GitHub browser traces also confirmed that the management course cards show the course, schedule, assignment status and lecturer in desktop and mobile layouts.

## 2026-12-08 — Dashboard on narrow workspaces

The monthly outlook fills its own row when four cards cannot fit. Teaching hours and fees retain their labels and each original currency remains visible. Short count cards stay compact. Quick links use two columns down to 320 px.

Chromium used fictional dashboard responses at widths from 320 to 1440 px in German and English and both themes. At 320 px the two-currency outlook no longer stretches the next-session count card, whose height fell from 271–299 px to 56 px. Teaching Day moved up 191–201 px and the shortcut links remained at least 56 px high. The forecast filled the unused row space at 960 px and retained the four-card layout at 1440 px. The eight checked views had no document overflow or scoped axe violations.

## 2026-12-08 — Course section selection and recovery

In Chromium at 320 and 390 px, pressing an arrow key in the mobile selector previously opened the first option immediately and moved focus into its content. Arrow keys now keep focus in the selector until **Öffnen / Open** is activated. Confirming with the keyboard focuses the selected section. The confirmation shares the selector's row and the single-row picker remains 89 px high. The path was also checked in the Academy course workspace.

At 320 px the Standard picker previously scrolled above the viewport on long course content. It now remains at the top after a 550 px scroll and the selected heading stays below it. A company with an older link to an unavailable exam receives a focused explanation and a link back to the course overview. The checks used fictional role and course responses in both languages and both themes, with no overflow or scoped axe violations in the reviewed views.

## 2026-12-08 — Calendar keyboard navigation

The calendar applies a topic filter after explicit confirmation and returns focus to the selector when a topic is added or removed. The date toolbar follows its visible order at narrow and wide viewport widths. Chromium exercised fictional appointments at 320 to 1440 pixels in German and English, in light and dark themes. The reviewed calendar views passed scoped axe and viewport overflow checks.
