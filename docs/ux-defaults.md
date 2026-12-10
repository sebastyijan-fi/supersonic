# Defaults chosen while building the app

The architect's instruction of 2026-12-09: build the whole product
surface, choose sensible defaults without asking, and write them here
so they can be reviewed in use. Each line is the builder's choice, not
a decision; say what bothers you and it changes.

Still asked first: protocol and signed-format changes, anything on a
server, deleting user data, heavy dependencies.

## Keeping music

| # | Default | Why |
|---|---|---|
| 1 | Three depths: **played** music is cache ("Recently played"); **Keep** puts one release on the shelf; **Back up this artist** takes everything of theirs, also what comes later. | The proposal to try. |
| 2 | Keep fetches the whole release at once, in the quality chosen, without playing it. | "Kept" should mean "works offline". |
| 3 | Taking a release off the shelf deletes nothing; it becomes cache. As with stopping a backup. | One rule for both. |
| 4 | "Remove from this computer" on a release also takes it off the shelf. On an artist it also ends the backup. No "are you sure": it can be fetched again. | Removal is said outright; the cost of a mistake is a download. |
| 5 | A single release of a backed-up artist has no remove button. | It would be fetched straight back. |
| 6 | "Recently played" shows at most 24 releases, last played first, only what is still here. | A shelf, not a history. |
| 7 | Over the storage limit, what went unplayed longest goes first; never kept, backed up, playing or your own. | Decided for backups; extended to Keep. |
| 8 | The storage limit starts at 10 GB, and cannot go below 1 GB. | |

## Finding music

| # | Default | Why |
|---|---|---|
| 20 | One search box at the top of the sidebar; results follow each keystroke; no search button. | It is local, so it is instant. |
| 21 | Search covers everything this computer knows: the library and what followed servers list. It says so when it finds nothing. | The index comes later; the box should not pretend. |
| 22 | Every word typed must be in the name or title, in any order, whatever the case. No fuzzy matching yet. | Predictable. |
| 23 | Results in fixed order: artists, releases, tracks, servers; at most 20 of each. A release is also found by a name in its credits. | |
| 24 | Typing in the search box does not fill the back button's history. | |

## The front page and following

| # | Default | Why |
|---|---|---|
| 30 | The app opens on the Front page, not the Library. | The proposal. |
| 31 | Sections, in this order, each hidden when empty: New from artists you follow; Out soon; New on your servers; Pick up where you left off (the six last played). | What you chose first, then what is merely nearby. |
| 32 | "New" has no age limit yet: the newest 24 by release date. | With few releases, a cutoff would leave the page empty. |
| 33 | Backing an artist up counts as following; the Follow button is hidden then. | One fewer thing to press. |
| 34 | Following is silent: no notifications yet. New releases just appear on the Front page. | Notifications are their own decision. |
| 35 | A followed artist's own servers are asked for news even if you do not follow those servers. | Otherwise following would depend on which server you happened to add. |
| 36 | An empty Front page says what to do next and links to the Library. | |

## Servers

| # | Default | Why |
|---|---|---|
| 50 | A server is shown under the name it gives itself, with its address (the host of its link) in small type right under it. | A name is only a claim; the address is where it really is. |
| 51 | The contact for notices is shown as plain text, not as a link, and without "mailto:". | The app opens nothing on its own. |
| 53 | Running a server is its own part of the menu, "Host → Run a server", shown to everyone, apart from Studio's "Your server" (where an artist's own music goes). | Running a server and being an artist are different things; one person may do either or both. |
| 54 | Pairing asks for two things, "Server address" and "Operator code"; the address field takes the server's link or the address the installer printed. | Whatever the installer shows can be pasted. |
| 55 | A refused code says what a code is (once, a day, five tries) and the command that makes a new one. | The only way out is on the server; say so. |
| 56 | The operator's page asks the server again every 30 seconds while open, and says so when the server is silent. | It is a status page. |
| 57 | Until the server has a contact for notices, a notice on the page says it will not be listed publicly; it is not blocked from anything. | Matches the rule: works by link, not listed. |
| 58 | An invite is made with one optional field ("Who is it for?") and lasts 14 days; no quota field yet. | Quotas are not enforced, so the app does not offer them. |
| 59 | The invite link is shown once in a box with "Copy link" and "Done", with the words that the server keeps no copy and that whoever has it can join. The list afterwards shows the note and state, never the link. | It is a secret until used. |
| 59a | Open invites have "Revoke" with no confirmation; used ones have no button. | Revoking an unused invite loses nothing; a new one is one click. |
| 52 | A server with no name and contact still works and shows under its address; its page says it gives no contact. | Decided when built; see `spec/feeds.md` 3a. |

## Studio

| # | Default | Why |
|---|---|---|
| 70 | "Your server" offers the invite link first ("Join with an invite"), and the pairing code second, as "for a server you installed yourself, from its command line". On the real node the code form answers that the app joins by invite. | An invite names its server; a bare code does not. A wart: the code form is there for the mock and should go or grow an address field. |
| 71 | Under the invite field: "The invite goes to that server and nowhere else. Your keys and your backup words never leave this computer". | The brief: the app never sends words or keys, and says so. |
| 72 | A server that does not answer when joining: "Try again in a while; the invite is not used up." | True, and the worry people will have. |
| 73 | Three of the twelve words are asked back, the same three each time the sheet is opened. Capitals do not matter. | Enough to show they were written down; a changing question would read as a trick. |
| 74 | After the words are confirmed the app cannot show them again, and says so. | They are deleted from the computer at that moment. |
| 76 | "Choose a folder" is the first, primary button on Publish; choosing files one by one and dropping them stay. | A folder of masters is how an album usually sits on disk. |
| 77 | A folder replaces what was in the form (credits stay). | Choosing a folder means "this is the release". |
| 78 | One to three tracks suggest a single, four to six an EP, more an album. Always changeable. | A guess that is usually right. |
| 79 | Lossy files in the folder are left out with a notice naming them: "Publish from the masters." | Encoding from MP3 would bake in its damage. |
| 80 | Publish has "A note to listeners (optional)", shown on the release as "From the artist". | Decided 2026-12-10: a signed field of the release. |
| 81 | Studio has "Your page": about you, links, gigs. Nothing is required, and under the form it says that saving makes it public. | The architect: every field optional, empty ones do not show. |
| 82 | A link has a name, an address and one of three kinds: "Support (shop, tips, merch)", "Elsewhere (website, newsletter, accounts)", "Other". The artist page shows "Support NAME" and "NAME elsewhere" (other links go under the second). | One list, as decided; two headings are enough for a listener. |
| 83 | Addresses must begin with https://, for links and for tickets. | The app opens nothing else, so nothing else is worth signing. |
| 84 | A gig is a day, a venue, and optionally a city and a tickets address. No time of day. | A day is what a listing needs; doors and stage times change. |
| 85 | A gig is shown to listeners until the day after its day (by UTC); the artist's editor keeps it until they remove it. | Somewhere it is still that day. Nothing of the artist's is deleted for them. |
| 86 | The artist page shows gigs under "Live", above the links; with no gigs there is no such section. | An artist who does not play live shows nothing missing. |
| 87 | No photo yet. | The field is in the signed profile; how the image travels is not built. |
| 75 | An artist follows the server they joined, automatically. | So that what they publish shows on their own Front page. |

## Playing

| # | Default | Why |
|---|---|---|
| 40 | Sound quality: a single "Data saver" switch (64 instead of 128 kbit/s), on the Sharing screen for now. | Moves to Settings when there is one. |
| 41 | At the end of a release playback stops. (Suggestions of what next: not built.) | The proposal to try. |

## Words

| # | Default |
|---|---|
| 60 | "Keep" / "✓ Kept"; "Back up this artist" / "✓ Backing up this artist"; "Remove from this computer"; "Recently played"; "Kept". |
| 61 | "This computer", never "device" or "node". "Server", never "origin". |
| 62 | With the backup words, on screen and on the printed sheet: "These are not crypto wallet words. Never enter them anywhere except Supersonic." (The architect's wording.) |
