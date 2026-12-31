# Winova Pulse repository instructions

Follow PROJECT_GUIDELINES.md. This component is a standalone, optional desktop
overlay; it has no Windows replacement entry points. Keep all native FFI in
src/overlay.rs and its child modules, pure layout/rasterization in src/lib.rs, src/activity.rs and src/motion.rs, and maintain the
acceptance and security evidence in docs/VERIFICATION.md. Never enable automatic
startup, shell integration, or a production release without explicit scope and
verified recovery. Do not merge while required checks or maintainer review
remain outstanding.
