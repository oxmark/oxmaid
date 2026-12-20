//! Architecture's seven built-in icons: `src/render/builtins.ts` (v12's `architectureIcons.ts`
//! and `unknownIcon`), each as the markup `writeFragment` writes for its `g`'s children, in
//! v12's 80 px square. Serialised from the 13.0.0 dist (`builtinIcons()` written by its
//! `SvgWriter`), so they are package constants, never input.

/// v12's pack, whose names a name without one resolves in (`fallbackPrefix`).
pub(crate) const BUILTIN_PACK: &str = "mermaid-architecture";

/// The square v12's icons are drawn in.
pub(crate) const ART_SIZE: f64 = 80.0;

/// The children of each built-in icon's `g`, by name.
pub(crate) const BUILTINS: [(&str, &str); 7] = [
    (
        "database",
        r##"<rect width="80" height="80" fill="#087ebf" stroke-width="0"/><path d="m20,57.86c0,3.94,8.95,7.14,20,7.14s20-3.2,20-7.14" fill="none" stroke="#fff" stroke-miterlimit="10" stroke-width="2"/><path d="m20,45.95c0,3.94,8.95,7.14,20,7.14s20-3.2,20-7.14" fill="none" stroke="#fff" stroke-miterlimit="10" stroke-width="2"/><path d="m20,34.05c0,3.94,8.95,7.14,20,7.14s20-3.2,20-7.14" fill="none" stroke="#fff" stroke-miterlimit="10" stroke-width="2"/><ellipse cx="40" cy="22.14" rx="20" ry="7.14" fill="none" stroke="#fff" stroke-miterlimit="10" stroke-width="2"/><line x1="20" y1="57.86" x2="20" y2="22.14" fill="none" stroke="#fff" stroke-miterlimit="10" stroke-width="2"/><line x1="60" y1="57.86" x2="60" y2="22.14" fill="none" stroke="#fff" stroke-miterlimit="10" stroke-width="2"/>"##,
    ),
    (
        "server",
        r##"<rect width="80" height="80" fill="#087ebf" stroke-width="0"/><rect x="17.5" y="17.5" width="45" height="45" rx="2" ry="2" fill="none" stroke="#fff" stroke-miterlimit="10" stroke-width="2"/><line x1="17.5" y1="32.5" x2="62.5" y2="32.5" fill="none" stroke="#fff" stroke-miterlimit="10" stroke-width="2"/><line x1="17.5" y1="47.5" x2="62.5" y2="47.5" fill="none" stroke="#fff" stroke-miterlimit="10" stroke-width="2"/><g><path d="m56.25,25c0,.27-.45.5-1,.5h-10.5c-.55,0-1-.23-1-.5s.45-.5,1-.5h10.5c.55,0,1,.23,1,.5Z" fill="#fff" stroke-width="0"/><path d="m56.25,25c0,.27-.45.5-1,.5h-10.5c-.55,0-1-.23-1-.5s.45-.5,1-.5h10.5c.55,0,1,.23,1,.5Z" fill="none" stroke="#fff" stroke-miterlimit="10"/></g><g><path d="m56.25,40c0,.27-.45.5-1,.5h-10.5c-.55,0-1-.23-1-.5s.45-.5,1-.5h10.5c.55,0,1,.23,1,.5Z" fill="#fff" stroke-width="0"/><path d="m56.25,40c0,.27-.45.5-1,.5h-10.5c-.55,0-1-.23-1-.5s.45-.5,1-.5h10.5c.55,0,1,.23,1,.5Z" fill="none" stroke="#fff" stroke-miterlimit="10"/></g><g><path d="m56.25,55c0,.27-.45.5-1,.5h-10.5c-.55,0-1-.23-1-.5s.45-.5,1-.5h10.5c.55,0,1,.23,1,.5Z" fill="#fff" stroke-width="0"/><path d="m56.25,55c0,.27-.45.5-1,.5h-10.5c-.55,0-1-.23-1-.5s.45-.5,1-.5h10.5c.55,0,1,.23,1,.5Z" fill="none" stroke="#fff" stroke-miterlimit="10"/></g><g><circle cx="32.5" cy="25" r="0.75" fill="#fff" stroke="#fff" stroke-miterlimit="10"/><circle cx="27.5" cy="25" r="0.75" fill="#fff" stroke="#fff" stroke-miterlimit="10"/><circle cx="22.5" cy="25" r="0.75" fill="#fff" stroke="#fff" stroke-miterlimit="10"/></g><g><circle cx="32.5" cy="40" r="0.75" fill="#fff" stroke="#fff" stroke-miterlimit="10"/><circle cx="27.5" cy="40" r="0.75" fill="#fff" stroke="#fff" stroke-miterlimit="10"/><circle cx="22.5" cy="40" r="0.75" fill="#fff" stroke="#fff" stroke-miterlimit="10"/></g><g><circle cx="32.5" cy="55" r="0.75" fill="#fff" stroke="#fff" stroke-miterlimit="10"/><circle cx="27.5" cy="55" r="0.75" fill="#fff" stroke="#fff" stroke-miterlimit="10"/><circle cx="22.5" cy="55" r="0.75" fill="#fff" stroke="#fff" stroke-miterlimit="10"/></g>"##,
    ),
    (
        "disk",
        r##"<rect width="80" height="80" fill="#087ebf" stroke-width="0"/><rect x="20" y="15" width="40" height="50" rx="1" ry="1" fill="none" stroke="#fff" stroke-miterlimit="10" stroke-width="2"/><ellipse cx="24" cy="19.17" rx="0.8" ry="0.83" fill="none" stroke="#fff" stroke-miterlimit="10" stroke-width="2"/><ellipse cx="56" cy="19.17" rx="0.8" ry="0.83" fill="none" stroke="#fff" stroke-miterlimit="10" stroke-width="2"/><ellipse cx="24" cy="60.83" rx="0.8" ry="0.83" fill="none" stroke="#fff" stroke-miterlimit="10" stroke-width="2"/><ellipse cx="56" cy="60.83" rx="0.8" ry="0.83" fill="none" stroke="#fff" stroke-miterlimit="10" stroke-width="2"/><ellipse cx="40" cy="33.75" rx="14" ry="14.58" fill="none" stroke="#fff" stroke-miterlimit="10" stroke-width="2"/><ellipse cx="40" cy="33.75" rx="4" ry="4.17" fill="#fff" stroke="#fff" stroke-miterlimit="10" stroke-width="2"/><path d="m37.51,42.52l-4.83,13.22c-.26.71-1.1,1.02-1.76.64l-4.18-2.42c-.66-.38-.81-1.26-.33-1.84l9.01-10.8c.88-1.05,2.56-.08,2.09,1.2Z" fill="#fff" stroke-width="0"/>"##,
    ),
    (
        "internet",
        r##"<rect width="80" height="80" fill="#087ebf" stroke-width="0"/><circle cx="40" cy="40" r="22.5" fill="none" stroke="#fff" stroke-miterlimit="10" stroke-width="2"/><line x1="40" y1="17.5" x2="40" y2="62.5" fill="none" stroke="#fff" stroke-miterlimit="10" stroke-width="2"/><line x1="17.5" y1="40" x2="62.5" y2="40" fill="none" stroke="#fff" stroke-miterlimit="10" stroke-width="2"/><path d="m39.99,17.51c-15.28,11.1-15.28,33.88,0,44.98" fill="none" stroke="#fff" stroke-miterlimit="10" stroke-width="2"/><path d="m40.01,17.51c15.28,11.1,15.28,33.88,0,44.98" fill="none" stroke="#fff" stroke-miterlimit="10" stroke-width="2"/><line x1="19.75" y1="30.1" x2="60.25" y2="30.1" fill="none" stroke="#fff" stroke-miterlimit="10" stroke-width="2"/><line x1="19.75" y1="49.9" x2="60.25" y2="49.9" fill="none" stroke="#fff" stroke-miterlimit="10" stroke-width="2"/>"##,
    ),
    (
        "cloud",
        r##"<rect width="80" height="80" fill="#087ebf" stroke-width="0"/><path d="m65,47.5c0,2.76-2.24,5-5,5H20c-2.76,0-5-2.24-5-5,0-1.87,1.03-3.51,2.56-4.36-.04-.21-.06-.42-.06-.64,0-2.6,2.48-4.74,5.65-4.97,1.65-4.51,6.34-7.76,11.85-7.76.86,0,1.69.08,2.5.23,2.09-1.57,4.69-2.5,7.5-2.5,6.1,0,11.19,4.38,12.28,10.17,2.14.56,3.72,2.51,3.72,4.83,0,.03,0,.07-.01.1,2.29.46,4.01,2.48,4.01,4.9Z" fill="none" stroke="#fff" stroke-miterlimit="10" stroke-width="2"/>"##,
    ),
    (
        "blank",
        r##"<rect width="80" height="80" fill="#087ebf" stroke-width="0"/>"##,
    ),
    (
        "unknown",
        r##"<rect width="80" height="80" fill="#087ebf" stroke-width="0"/><text x="21.16" y="64.67" fill="#fff" font-family="ArialMT, Arial" font-size="67.75px">?</text>"##,
    ),
];
