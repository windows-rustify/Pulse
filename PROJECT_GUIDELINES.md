# Windows-Rust — Project Engineering Guidelines

**Version:** 1.1  
**Status:** Project-wide engineering standard  
**Applies to:** All applications, desktop components, installer, updater, recovery tools, shared crates, tests, documentation, dependencies and build/release workflows.

## 1. Purpose

Windows-Rust provides an independent, lightweight, secure, Rust-based suite of replacements for standard Microsoft Windows applications and desktop components. The goal is to retain the practical functionality and familiarity users expect from Windows while reducing unnecessary resource consumption, complexity and distractions.

The project replaces applications and, where supported, selected desktop integrations. It does not replace the Windows operating system, modify protected system binaries, or weaken the operating system's security protections.

### 1.1 Binding rules

The following are non-negotiable:

1. **Functional parity:** Preserve all standard, non-AI capabilities of the corresponding Windows application for every claimed supported version.
2. **No AI:** No Copilot, generative AI, automated AI assistants, AI inference or AI-dependent functionality anywhere in the shipped product.
3. **Familiar design:** Make Windows users feel immediately at home through familiar workflows, terminology, navigation, shortcuts and accessibility conventions, while maintaining an original, recognisably distinct interface and original assets.
4. **Security first:** Every change must be assessed and tested for security implications.
5. **Functionality first:** Every change must be tested against its intended behaviour and relevant existing behaviour.
6. **UI verification:** Every change must be checked for unintended visual or interaction regressions against the approved design baseline and relevant Windows reference workflows.
7. **Performance and size:** Applications must be fast, responsive and resource-efficient. Avoid unnecessary dependencies, processes, executable size and installed data.
8. **Modular replacement:** The central installer must install selected components and activate them as replacements for the corresponding Windows applications at all supported entry points. Components must also be independently usable, repairable and removable wherever technically possible.
9. **Safe restoration:** Preserve the original Windows applications and the ability to return to the pre-installation configuration; offer restoration to Microsoft defaults where supported.
10. **No unverified releases:** Do not merge or ship a change unless all applicable mandatory checks have passed and the evidence is recorded.

In this document, MUST and MUST NOT define requirements. SHOULD defines a strong preference which must be justified if not followed. MAY defines an optional approach. Changes to these requirements require explicit project-owner approval; individual pull requests cannot quietly redefine them.

## 2. Product scope and feature parity

### 2.1 Functional parity contract

Every replacement MUST have a maintained feature-parity specification before implementation begins. The specification MUST identify:

- The original Windows application, reference Windows edition, version/build and app version.
- Supported Windows editions, architectures and integration modes.
- Every standard non-AI feature, command, menu operation, setting, file type, shortcut, contextual action and relevant error behaviour.
- Standard accessibility, keyboard, mouse and touch interaction where supported.
- Dependencies on Windows services or platform facilities, permissions and any offline/online requirements.
- Interoperability with Windows, associated file types, third-party applications and existing user data.
- Differences required by safety, licensing, unsupported platform facilities or explicit project scope.

Features MUST be tracked individually. A feature is complete only when implemented, verified and documented. An application MUST NOT be advertised as a complete replacement while required non-AI capabilities are missing.

Use this matrix for each application:

| Feature ID | Windows behaviour and reference | Windows-Rust behaviour | Status | Functional tests | UI evidence | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| APP-001 | Describe operation, version and expected result | Describe matching operation | Planned | Test IDs | Screenshot/test IDs | Dependencies |
| APP-002 | Describe feature | Explain constraint and proposed alternative | Blocked | Test IDs | Evidence | Owner decision required |

Permitted statuses: Planned, In Progress, Implemented, Verified, Blocked, and Excluded (AI-only). A blocked requirement remains visible. Partial replacements may be released as clearly labelled previews if their incomplete capabilities and installation limitations are disclosed; do not use the “full replacement” label prematurely.

Reference behaviour MUST be re-evaluated when a supported Windows application or OS build changes. Add newly introduced non-AI features to the matrix rather than silently dropping existing support.

### 2.2 No AI or Copilot

The suite MUST NOT ship:

- Copilot integrations, buttons, chat panels, AI summaries, generative writing or image features.
- Local or remote AI/ML model inference for product features, model downloads, AI SDKs or AI service integrations.
- AI-driven recommendations, prediction, automation or dependency on AI infrastructure.
- Background data collection for training or AI services.
- Links or promotional surfaces inviting users to activate AI/Copilot.

Ordinary deterministic algorithms, conventional search, spell checking, syntax highlighting, filters, rules, macros, codecs and signal processing are permitted, provided they do not rely on AI functionality. If an upstream feature has both AI and conventional modes, implement the conventional functionality without its AI dependency.

Development tools are outside the shipped-product prohibition; every generated contribution remains subject to the same review, test and security requirements as manually written code.

## 3. User interface and accessibility

### 3.1 Design and interaction principles

The design MUST be familiar to Windows users but independently created. Preserve functional conventions such as natural menu grouping, meaningful names, standard keyboard shortcuts, predictable window controls, contextual actions, logical tab order and conventional error messages.

Use an original visual system, icons and artwork. Do not copy proprietary assets, reproduce the exact proprietary arrangement or visual styling of a Microsoft application, or create a visually indistinguishable clone. Similarity of purpose and interaction is encouraged; the appearance must remain distinguishable.

All components SHOULD use a shared theme, typography, spacing, control library, focus states and design tokens. They MUST support appropriate light and dark modes, system colours and high-contrast settings. Do not introduce decorative elements, unnecessary onboarding, advertising or promotional prompts into standard workflows.

### 3.2 UI comparison on every change

Maintain two separate references:

1. **Windows reference:** Record corresponding Windows workflows, control semantics, accessibility, information hierarchy and task completion. Reference screenshots may be retained for internal evaluation where permitted; do not redistribute proprietary visual assets as project assets.
2. **Windows-Rust approved baseline:** Version-controlled screenshots and automated interaction/accessibility expectations for our original interface.

For each change, compare applicable before/after Windows-Rust screenshots or UI assertions, and verify that the affected workflow retains the intended Windows conventions. Every pull request MUST include a UI impact report even if the change has no graphical effect. For a non-UI change, run the relevant UI smoke/regression suite and record why no visual change is expected.

Minimum applicable coverage:

- Light, dark and high-contrast themes.
- Common DPI scales (100%, 125%, 150%, 200%) and window resizing.
- Narrow/wide layouts and multi-monitor operation where relevant.
- Keyboard navigation, focus visibility, accessible names and screen-reader compatibility.
- Mouse, touch and keyboard interaction as applicable.
- Long paths, localisation, non-ASCII text, empty/error/loading states.
- Relevant menus, dialogues, notifications and confirmation flows.

Pixel-diff thresholds apply only to the project's own approved baseline. Use deterministic test input, DPI, theme and fonts; mask only documented dynamic values such as timestamps. Unexpected differences fail the UI gate. Intentional differences require review before updating the baseline; do not auto-approve snapshots simply to pass CI.

## 4. Security and privacy

### 4.1 Secure architecture

- Use safe Rust by default. Isolate unavoidable unsafe code and FFI in small, reviewed modules with explicit safety invariants, ownership/lifetime documentation and boundary tests.
- Use supported Windows APIs and documented integration mechanisms wherever possible. Never bypass UAC, protected default-app choice mechanisms, Defender, SmartScreen, code integrity or user permissions.
- Run ordinary applications without administrator privileges. Use narrowly scoped, explicit elevation for individual operations that require it.
- Validate untrusted files, paths, archives, manifests, URIs, IPC messages, filenames and command arguments. Bound allocations, parsing depth, execution time and data sizes.
- Prevent injection, path traversal, insecure DLL loading, arbitrary command invocation, unintended symlink/reparse-point traversal, privilege escalation and race conditions.
- Preserve Windows access controls and consent prompts. Administrative utilities must not let lower-privileged users silently cause privileged actions.
- Keep secrets and personal data out of source control, diagnostics and crash reports. Prefer OS-backed credential storage when needed.
- No telemetry or analytics by default. Any optional diagnostics must be transparent, opt-in, minimised and revocable. No unnecessary background network access.
- Do not hide or disable security-related operating system protections. Do not alter credentials, authentication or security-sensitive services to achieve cosmetic or performance improvements.

### 4.2 Dependency and supply-chain requirements

Dependencies MUST have a documented purpose, acceptable licence, security/maintenance review and reasonable size impact. Pin reproducible versions using Cargo.lock for distributable applications.

Check security advisories, dependency policies, licence compatibility and secret leakage on every change. A known exploitable vulnerability, untrusted release artifact, secret exposure or unexplained integrity failure blocks delivery.

Protect CI credentials, signing keys and release permissions. Do not run untrusted pull-request code with privileged credentials or deployment access. Generate a software bill of materials and a signed or otherwise verifiably authenticated release manifest; verify the manifest, package hashes and trust chain before installation or update. An invalid, untrusted or malformed package MUST be rejected.

### 4.3 Mandatory per-change security testing

Every change MUST include:

- Automated security and dependency scans.
- Relevant security regression tests and negative/error-path tests.
- Review of newly added permissions, OS changes, unsafe code, dependencies, file/network access and elevation or IPC boundaries.
- Malformed-input and boundary-condition tests for affected parsers and data-processing components.
- Explicit confirmation of whether the threat model changed; update the threat model if it did.

Add fuzzing or property-based tests for complex untrusted-input parsers, protocol handling and critical safety invariants. Run relevant bounded fuzz/regression cases in the per-change pipeline and more extensive campaigns on scheduled builds.

Security-sensitive changes (installer, updater, shell, privileged utilities, persistence, authentication, file operations and unsafe/FFI) require dedicated review, targeted adversarial tests and controlled Windows VM testing before merge. A scanner passing alone is not evidence of security.

## 5. Performance and footprint

Performance is a product requirement, not an optional polish phase.

- Implement in Rust by default, with narrowly justified native bindings or external components where needed.
- Prefer focused libraries and shared reusable code; avoid web runtime dependencies, redundant copies of frameworks, unnecessary services, busy-wait loops, excessive polling and startup work.
- Use event-driven behaviour, efficient resource lifetimes, lazy loading, appropriate concurrency and bounded caches.
- Never compromise safety, accessibility or required functionality solely to improve a benchmark.

### 5.1 Per-application budgets

Before an application is considered production-ready, establish and version an explicit budget using measurements of the equivalent Windows reference application on the same test environment.

Record at least:

| Metric | Measurement |
| --- | --- |
| Cold and warm startup | Time from launch to first usable, responsive interface |
| Responsiveness | Time to complete representative user interactions |
| Memory | Idle and peak working set during representative tasks |
| CPU | Idle CPU and CPU during representative tasks |
| Disk footprint | Compressed package, executable and total installed size |
| Background activity | Processes, handles, timers, network and disk activity when idle |
| Throughput | Relevant app-specific tasks, e.g. file enumeration or media loading |

Record OS build, hardware/VM configuration, architecture, release build profile, input dataset, measurement method, sample counts and variability. Use repeatable tests, comparable settings, equivalent functionality and representative workload sizes. Keep raw results, median and tail latency where useful.

Aim to improve startup time, idle resource use and total installation size relative to the Windows counterpart when meaningful. Do not claim performance superiority without evidence. Some reference applications share system resources; account for that limitation when comparing footprint.

### 5.2 Performance gate

Run affected release-build benchmarks and binary/package-size checks for every change. The CI pipeline MUST report deltas against the established Windows-Rust baseline and check component-specific budgets. A statistically credible regression beyond an approved tolerance or a budget violation blocks merge until corrected or explicitly accepted by the project owner through a documented, evidence-based budget revision.

Initial tolerances MUST be established from actual measurement noise and a recorded baseline, not arbitrary universal limits. Changes to measurement conditions or baselines require review. Update baselines only after a verified intentional change, never to conceal a regression.

## 6. Architecture and interoperability

- Develop separately buildable application crates in a Cargo workspace unless a different arrangement is explicitly justified.
- Separate UI, domain logic, Windows API access and privileged operations into testable boundaries.
- Share design tokens, controls, accessibility helpers, configuration, diagnostics and OS integration abstractions.
- Keep the file manager independent from the desktop shell. Keep optional desktop modules independent where their dependencies allow.
- Use versioned settings and migration routines. Preserve existing user data and compatibility with previous releases.
- Avoid hidden dependencies between optional modules; declare required versions and compatibility in component manifests.
- Keep diagnostic information accessible without requiring an internet connection.
- Implement standard file formats and Windows interoperability without assuming exclusive ownership of the machine.

Platform support is an explicit contract. Validate the supported Windows version, edition and architecture for each component and integration mode. Never imply that standalone application support guarantees availability of all shell replacement mechanisms.

## 7. Installation, updating and recovery

### 7.1 Installer and management application

The installer MUST allow independent selection, installation, update, repair, removal and restoration of compatible components. Present a clear installation plan including required elevation, dependencies, reboots, changes to defaults and known limitations. Require explicit consent for changes with system-wide or destructive consequences.

Use named, versioned, authenticated packages. Installation MUST be idempotent, repeatable and transactional where possible. Preserve a durable operation journal before writing configuration. Record original values, scopes, types and whether values existed, so rollback can restore the actual original state.

- Never delete, rename, overwrite or patch protected Windows executables to install a replacement.
- Respect Windows user-choice interfaces for default file/protocol associations; guide the user through necessary confirmations.
- Detect unsupported Windows editions or versions and offer standalone use instead of unsafe integration.
- Detect conflicts and pre-existing third-party settings; do not silently overwrite them.
- Request only the privileges required for the selected operations.
- Reboot or sign out only when necessary, with a clear user choice. Verify installation state after restart.
- Reject invalid signatures, incorrect hashes, path traversal and insufficient disk space. Interrupted downloads must not leave trusted-looking incomplete packages.

### 7.2 Actual replacement and activation contract

The installer is not merely a download manager or launcher. Its primary **Install and replace** mode MUST install the selected application and activate its supported Windows integrations so normal use opens Windows-Rust rather than the corresponding Microsoft application. Standalone installation MAY be offered as a separate mode, but MUST NOT be presented as successful replacement.

Each component MUST define an activation manifest describing all relevant entry points, the documented mechanism for each supported Windows edition/build, scope (current user or all users), required permissions or Windows confirmations, verification procedure, dependencies and corresponding undo operation. Entry points may include:

| Component | Replacement entry points to assess and verify |
| --- | --- |
| Calculator / Notepad | Standard user-facing shortcuts, supported launch mechanisms and relevant file associations for Notepad |
| Media Player / Photos | Supported audio, video or image file associations, Open With registration and relevant launch shortcuts |
| File Explorer | Supported folder-opening and launch entry points; standalone use when full integration is unavailable |
| Task Manager / Registry Editor / Disk Management | Supported system launch entry points and administrative workflows, retaining appropriate elevation and permissions |
| Desktop / Taskbar / Start Menu | Supported shell configuration, component dependencies, post-sign-in startup and normal desktop interactions |

This table describes targets, not a guarantee that Windows allows every entry point to be redirected. Do not use protected-binary replacement, unsupported security bypasses or misleading status reporting to force parity. Record limitations by edition/build, and leave inaccessible entry points untouched. If user interaction in Windows Settings is required, guide the user through confirmation and verify the result. If a component cannot genuinely take over its intended entry points, report partial integration or standalone availability instead of claiming complete replacement.

The management application MUST show the current verified state of each component: Not installed, Installed (standalone), Activating, Awaiting user confirmation/restart, Active replacement, Partially integrated, Restoring, Restored, or Failed. Re-check real Windows configuration rather than trusting an installation flag. Report drift caused by Windows updates or changes outside our installer and offer repair without silently overriding user choices.

A replacement transaction MUST perform the following sequence:

1. Preflight checks: compatibility, dependencies, consent and ability to restore the original integration.
2. Record a durable snapshot and undo journal of every proposed configuration change, including original user choices and ownership/scope.
3. Install and verify the new executable/package before redirecting anything.
4. Apply supported integrations with explicit elevation or user confirmation when required.
5. Validate application launch and affected entry points, after sign-out/restart if necessary.
6. Commit the transaction only when verification succeeds; otherwise roll back failed changes or clearly report and safely resolve a pending user-confirmation state.

### 7.3 Restoration contract

Provide two clearly distinct modes:

1. **Restore previous configuration:** Revert the suite-owned changes to the configuration that existed before installation.
2. **Restore Microsoft defaults:** Return selected components to the original Microsoft alternatives using supported Windows mechanisms and user confirmations where required.

The management application MUST expose **Restore Windows application** for every active replacement and **Restore all Windows applications** for the suite. Restoration must remain available after restart, after later suite updates and long after initial installation, without requiring an internet connection for locally stored configuration and original applications. The user must be able to restore selected Windows integrations while leaving other Rust components installed, or optionally remove the restored Rust applications. Restoring an application MUST undo its suite-owned entry-point changes, verify that the original or prior selected application launches again, and only then remove replacement files if requested. Do not uninstall a replacement while supported entry points still depend on it. Respect user confirmation requirements when restoring default apps.

Support per-component rollback and full restoration. Preserve original applications, unrelated registry settings, user files and third-party changes made since installation. Detect conflicting later changes and prompt instead of overwriting them blindly.

A separate recovery executable MUST be usable even when the suite UI or desktop shell fails. Keep a documented manual recovery route independent of the new shell; do not rely solely on a restore point or on a functioning replacement Task Manager. A Windows restore point may provide additional protection where supported, but is not a substitute for the journal.

Desktop integration MUST be opt-in and tested for startup, shell crash, repeated crash, rollback and power loss during installation. Keep an independently runnable recovery tool and protected, versioned recovery records available across updates; after full restoration, verify no suite-owned integration remains active and preserve recovery information only as necessary for a later safe recovery or audit. Provide a verified way to reach the original Windows environment. Do not activate untested shell replacement modes on a real user's primary installation.

### 7.4 High-risk administrative applications

Disk management, registry editing, services, device management and process-management operations need additional safety requirements:

- Present a preview of the exact action, target and expected consequences before destructive changes; require explicit confirmation.
- Identify disks, partitions, devices and processes unambiguously; do not infer a target from an ambiguous label.
- Use read-only inspection by default where appropriate.
- Check permissions, validity, conflicts and operation preconditions before execution.
- Make cancellation and failure handling explicit. Do not promise recovery for irreversible operations.
- Test destructive workflows against disposable virtual disks, test registry hives, mock processes and isolated Windows VMs, never the user's real data or production system.

## 8. Mandatory verification for every change

Applies to all commits intended for integration, including documentation-only changes, dependency updates, refactors, generated contributions, UI changes, automated fixes and hotfixes. The orchestration pipeline must be invoked on every change; impact-based selection may limit heavyweight suites but MUST NOT omit the three core security, functionality and UI checks.

### 8.1 Required gates

| Gate | Required evidence |
| --- | --- |
| Formatting and lint | Formatting check, lints, build and release-build status; no unexplained new warnings |
| Security | Dependency/advisory and secret scans, security regression/negative tests, reviewed threat impact |
| Functionality | Unit and integration tests, parity matrix updates, relevant end-to-end tests and smoke tests |
| User interface | Approved baseline comparison, interaction/accessibility smoke tests and Windows-reference workflow verification or documented no-impact result |
| Performance | Affected release benchmarks, size deltas, budget checks and any measured regression explanation |
| Installer and recovery | Manifest/dependency validation, replacement-entry-point verification, and applicable install, update, uninstall, delayed restore, rollback and reboot tests |
| Compatibility | Applicable supported OS/edition/architecture checks and a recorded test matrix |
| Review | Human or authorised maintainer review of change intent, results and known limitations |

For example, Cargo formatting, Clippy, workspace tests, dependency/advisory checks, security tests, UI automation and benchmark scripts can form the standard CI pipeline. These tools are examples, not a substitute for the required evidence.

Run quick checks locally before submitting changes. CI MUST rerun the mandatory gates for the exact candidate commit. Shared crate changes MUST test affected dependants. The CI branch-protection policy MUST reject incomplete, skipped without justified applicability, failed or missing mandatory results.

For a documentation-only change, run security and core smoke checks, record no binary/UI/performance changes with matching build artifacts or equivalent proof, and run document/link validation. For an infrastructure change, test the impacted build and verification paths, not only the application.

If infrastructure is unavailable or a test is flaky, the change is not verified. Investigate or restore verification; do not mark a failed or missing result as a pass. Security and correctness failures cannot be waived to expediently ship a release. Do not weaken tests, remove required coverage or alter snapshots to conceal failures.

### 8.2 Test levels

- **Unit:** Deterministic domain logic, calculations, invariants and error paths.
- **Integration:** File I/O, OS APIs, settings, IPC and boundary behaviour.
- **Functional/end-to-end:** Representative user workflows, parity features and real Windows operation.
- **UI/accessibility:** Interaction automation, Windows-Rust visual regression baselines, keyboard and accessibility checks.
- **Security:** Trust boundaries, negative inputs, permissions, malformed data, supply-chain and regression tests.
- **Performance:** Release build measurements and binary/package-size reports.
- **Recovery:** Install, failed/interrupted installation, update, restore individual components, full restoration and reboot verification.

Use fixtures and deterministic mocks for fast tests, and actual isolated Windows VMs for system behaviour. Linux-only CI or a successful cross-compile is not adequate evidence of Windows integration correctness. Before release, run the full supported configuration matrix; test shell/installer changes on applicable Windows editions and architectures, not just one development machine.

### 8.3 Change report (required pull request template)

```markdown
## Change and scope
- Components:
- Reason:
- Feature IDs / reference Windows version:
- User-visible changes:
- Permissions / integration / dependency changes:

## Verification
- [ ] Formatting, lint and builds passed.
- [ ] Security scans and relevant security tests passed.
- [ ] Functional tests and parity checks passed.
- [ ] UI reference/workflow comparison and regression checks passed or no UI delta evidenced.
- [ ] Performance and size checks passed.
- [ ] Installer/recovery tests passed where applicable.
- [ ] Relevant Windows versions/editions/architectures tested.
- [ ] New behaviour, limitations and documentation recorded.
- [ ] Reviewer approved the exact candidate commit.

## Evidence
- CI run / commit SHA:
- Security findings and resolution:
- Functional test results:
- Before/after GUI screenshots or automation reports:
- Windows workflow comparison:
- Startup, RAM, CPU and package-size deltas:
- Installation/recovery results:
- Compatibility coverage:
- Remaining risks / blocked functionality:
```

## 9. Release policy and definition of done

A change is done only when it satisfies its acceptance criteria, feature-parity requirements and all per-change gates; test results are attached to the exact candidate revision; no unresolved security or functional failures remain; and any intentional appearance or performance changes have been reviewed.

An application may be labelled a production-ready Windows replacement only when all required non-AI features for the declared reference scope are verified, supported integration modes are documented, performance targets are met, and its installation and restoration procedures are proven.

A suite release MUST include:

- Signed or otherwise verifiably authenticated packages and update metadata.
- Release notes, component versions, compatibility matrix and supported installation modes.
- Test and benchmark summaries, known limitations and documented recovery steps.
- An accurate feature-parity status report.
- Successful clean installation and activation at supported entry points, upgrade from supported previous releases, per-component restoration, full restoration after restart and later versions, component removal, interrupted-install rollback and post-reboot verification on the supported matrix.

Unverified, preliminary or partially implemented functionality must be labelled honestly. “Works on my machine” is never sufficient.

## 10. Governance and maintenance

- Keep this document at the repository root as the canonical engineering standard. Reference it from AGENTS.md, CONTRIBUTING.md, pull request templates and CI documentation.
- Maintain application-specific parity matrices, threat models, design baselines, test plans and benchmark budgets under version control.
- Make security fixes and Windows compatibility updates a continuing maintenance responsibility.
- Any proposed modification to these guidelines requires a clear rationale, review of the effects on users and explicit project-owner approval.
- No application may claim compliance simply because it adopts these guidelines; compliance must be demonstrated by actual test evidence.

**Core principle:** Preserve the functionality users expect, make the experience familiar, make it lighter, keep it secure, and always provide a safe way back.
