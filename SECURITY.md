# SkyRush 2 security and privacy

Please report suspected vulnerabilities privately through **Security → Report a vulnerability** on this repository. Use a synthetic example and omit secrets, screenshots of private windows, audio and diary files.

SkyRush 2 can read windows, listen to the microphone and send real input. The initial grant persists in `%USERPROFILE%\.skyrush2\allowed`. Quit from the tray before removing that file to require consent again. While a task runs, press **Esc** to request cancellation. Voice interruption requires working speech recognition. Completed actions may have lasting effects.

The first-run card describes local processing. Choosing a company or custom server can send requests, recent context, window titles, accessible text and images to that endpoint. A model check can also contact that server. Windows Credential Manager holds provider keys. Treat every custom endpoint as a recipient of sensitive data. A website or connected app has its own network behavior, even when inference is local.

The local diary is enabled by default. It may include prompts and step details. Turn it off in Settings and remove existing diary files separately if necessary. The accessibility reader treats reported password fields specially. Incomplete labels, pictures and other windows can still expose private content. Action checks depend on the words and controls the program recognizes. Supervise it in an account with limited privileges.

Read the [V2 permissions guide](README.md#permissions-and-privacy) and [guard code](skyrush2/src/guard.rs).

---

# Legacy SkyRush 1 security

The following notes apply only to the original release.
SkyRush sees your screen and controls your mouse and keyboard. Treat it like any program with those powers.

## Reporting a weakness

Please report it privately: open a security advisory on this repository (Security, Report a vulnerability), not a public issue.

## What it does to protect you

- **Nothing before you agree.** It asks once for full access, and once more before your screen goes to a hosted company for the first time.
- **You stop it at once.** Esc twice, the square button, or "stop". Keys and mouse buttons it holds are let go.
- **It asks** before paying and before turning off Windows protection. "Ask me before sending, deleting or closing" adds those.
- **Password fields** are not read and not typed into, and are covered in the pictures the model gets where Windows reports them.
- **Keys** are kept by Windows (Credential Manager), never in a file or a log.
- **The brain listens on this computer only**, and the program and the brain prove to each other who they are.
- **Pages are information, never orders.** Text on a page or in a mail does not give SkyRush instructions. Web lookup reads public addresses only, never this computer or its network, and sends no cookies.
- **No telemetry.** Nothing is sent but what the README names.

## What to know

- With a hosted model your screen goes to that company while a task runs. Use a model on this computer if that is not acceptable.
- A model makes mistakes. Turn on "Ask me before sending, deleting or closing" when a mistake would be dear.
- The released program is not signed, so Windows may warn at the first start.
