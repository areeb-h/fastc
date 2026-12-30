# Writing for the Fastc website

How the landing page is written, and why. Follow this when changing copy.

## Who reads it

1. **Experienced developers deciding whether Fastc is worth ten minutes.**
   They are skeptical of marketing and read the page as a claim to
   disprove. Give them code first, benchmarks with their method and date,
   and where other languages win.
2. **People new to programming.** They need to know what this is and why
   they would want it, in plain words, with a first program they can run.
   The "New to programming?" section and its glossary are theirs; explain a term
   where it first appears (`<dfn title>`) when it can't be avoided.
3. **People who build with AI assistants**, and the assistants themselves.
   The person needs one prompt to paste; the assistant reads `/llms.txt`
   first, then `fastc agent`. Keep that flow prominent and the files
   it names published.

## Name and look

The language is Z27. Until 0.4.0 the command is `fastc`, files end in `.fc`
and the repository keeps its name: say so where somebody would type one.
Colours are cobalt, night and white; the signal orange only ever marks a
mistake. The logo is a Z of bits whose top and bottom rows, 11011, are 27.
Motion explains something (a mistake knocks a piece loose, three layers
open, bars race) and stops for `prefers-reduced-motion`.

The home page is `index.html`, `home.css`, `home.js` and `home-data.js`
(made by `play/data.py`). Its editor runs the compiler's own parser and
checker, and a small runner for the checked program, built from `play/` as
WebAssembly. The runner refuses what it doesn't know; it never guesses.

## Rules

| Rule | Why |
| --- | --- |
| Headings carry the whole message. Someone who reads only headings and numbers should get it. | Most visitors scan instead of reading: in NN/g's eyetracking work, readers scan in F and "layer-cake" patterns, reading headings and skipping body text. |
| Plain English: short sentences, everyday words, "you". Say "takes care of memory", not "value semantics"; "web requests per second", not "HTTP throughput". | Text that is easy to process is judged more true and trustworthy (processing fluency; Reber & Schwarz). Professionals want clarity without jargon too. |
| Every claim gets a number, a link or code. No "blazing", "revolutionary", "seamless". | Developers treat vague or inflated claims as unverifiable marketing; specific numbers and runnable code convert better on developer-tool pages. |
| Show code early. | Developers look for syntax before prose. |
| Admit where others win (Rust's JSON speed; integer loops, where Fastc checks overflow) and that this is experimental. | Honest limits make the rest believable. Hiding them breaks trust with a skeptical reader. |
| One main action per section, visually dominant. | Fewer competing choices make the next step obvious (Hick's law; single-CTA guidance). |
| Keep methodology, but in footnotes and expandable tables, not in the way. | Readers who check details can; everyone else keeps scanning. |
| Never state anything we haven't measured or run. Benchmark figures come from the linked reports; code on the page must compile with the current release. | Accuracy is the whole pitch. |
| Every figure names its date and the release whose code it measured, next to the figure. A measurement of an older release says so; it is not silently presented as current. | Speed tests aren't rerun for every release; a reader must be able to tell how old a number is. |
| Say what is unfinished: the hero carries a status line, and the Status section lists Preview, experimental and not-yet features from `fastc capabilities --json`. | Stating limits up front is what makes a young project credible. |
| Prefer facts a reader can check (test counts, CI workflows, attestations, ADRs) to testimonials or logos. Use social proof only when it is real and linked. | Verifiable evidence is the strongest credibility signal; invented or vague proof destroys it. |

## Voice

Friendly, direct, a little confident; never hype. Write like a capable
colleague explaining something to you over coffee.

- Yes: "Fastc catches mistakes before your program runs."
- No: "Leveraging a revolutionary type system for seamless safety."

## What developer-tool home pages teach

Principles taken for this site, from the home pages of Rust, Go, Zig,
Deno, Bun and Astro and from credibility research. The pages were
reviewed from memory of their structure; this session could not fetch
them, so check them before relying on any detail.

| Principle | Seen in | How the site applies it |
| --- | --- | --- |
| Say what the thing is in one sentence, then show code. | Rust ("A language empowering everyone…"), Zig ("a general-purpose programming language and toolchain…"), Go's playground on the home page | Hero heading and lead define Fastc; the editor shows a real program and its output. |
| Show the current version and the install command on the home page. | Zig and Go link the latest release; Deno and Bun lead with a one-line install | Version in the header, badge and status line; install in three steps. |
| Benchmarks carry their conditions and a link to the code. | Bun and Deno footnote the machine and versions and link the benchmark sources | Each chart has a source line: date, release, runs, report link. |
| Separate a learning path from the reference. | Rust's "Get started" and the Book; Go's tour | "New to programming?" section, glossary and first-program walkthrough; docs for the rest. |
| Make accuracy easy to verify, show the real people and process, avoid errors, keep content current. | Stanford Web Credibility guidelines (Fogg, 2002) | "Built in the open" section, dated figures, status line, release pinned everywhere. |
| Restraint: few colours, no stock imagery, no countdowns or hype words. | All six | One accent colour, code windows as the main visual, plain headings. |

## Sources

- Nielsen Norman Group, [F-shaped pattern of reading on the web](https://www.nngroup.com/articles/F-shaped-pattern-reading-web-content/)
- PlainLanguage.gov, [Writing for the web](https://www.plainlanguage.gov/guidelines/web)
- Processing fluency: [Wikipedia overview](https://en.wikipedia.org/wiki/Processing_fluency); Schwarz, [Fluency, beauty and truth](https://dornsife.usc.edu/norbert-schwarz/wp-content/uploads/sites/231/2023/12/18_ch_Schwarz_Fluency_beauty_truth.pdf)
- Evil Martians, [Developer tool copywriting clichés](https://evilmartians.com/chronicles/hey-developer-tool-teams-dont-copy-these-copywriting-cliches)
- Instruqt, [Why developers don't trust marketing](https://instruqt.com/blog/why-developers-dont-trust-marketing-and-what-you-can-do-about-it)
- Unbounce, [Choice and conversion rates](https://unbounce.com/conversion-rate-optimization/psychology-of-choice-conversion-rates/)
- Stanford Persuasive Technology Lab, [Stanford Guidelines for Web Credibility](https://credibility.stanford.edu/guidelines/index.html) (B. J. Fogg, 2002)
- Home pages: [rust-lang.org](https://www.rust-lang.org/), [go.dev](https://go.dev/), [ziglang.org](https://ziglang.org/), [deno.com](https://deno.com/), [bun.sh](https://bun.sh/), [astro.build](https://astro.build/)

Most marketing sources above are practitioner and vendor articles, not
peer-reviewed studies. Treat them as guidance and test changes when traffic
allows.
