# Fifth-round validation (2026-10-10)

One source fix: [reaction eligibility](reaction-gates-audit.md). Rail crouch and active category-10 catches defer pending requests without random draws; expired eligible requests clear, negative scheduled ages wait, and finish phase 2 remains eligible airborne at rate 0.75.

Two audit-only outcomes: [rail pop](rail-pop-audit.md) already matches the original speed denominator and guards, so its false deviation was removed. [Time warning](time-warning-audit.md) requires missing event-timer/rule setup; no elapsed-clock substitute was added. Its catalogue now specifies truncation rather than rounding and is marked partly read until warning-cache initialization/reset is resolved.

Normal retail-data workspace tests pass: 223 riding unit tests, executable literals and all ten unchanged trace baselines. Workspace/game all-target clippy and 22 game tests pass. No baseline acceptance, live PCSX2 comparison or unrelated behavior changes. The code map was regenerated.
