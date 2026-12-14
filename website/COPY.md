# Writing for the Fastc website

How the landing page is written, and why. Follow this when changing copy.

## Who reads it

1. **Developers deciding whether Fastc is worth ten minutes.** They are
   skeptical of marketing and read the page as a claim to disprove.
2. **AI coding agents** sent to "use Fastc". They read `/llms.txt` first,
   not the page.

## Rules

| Rule | Why |
| --- | --- |
| Headings carry the whole message. Someone who reads only headings and numbers should get it. | Most visitors scan instead of reading: in NN/g's eyetracking work, readers scan in F and "layer-cake" patterns, reading headings and skipping body text. |
| Plain English: short sentences, everyday words, "you". Say "takes care of memory", not "value semantics"; "web requests per second", not "HTTP throughput". | Text that is easy to process is judged more true and trustworthy (processing fluency; Reber & Schwarz). Professionals want clarity without jargon too. |
| Every claim gets a number, a link or code. No "blazing", "revolutionary", "seamless". | Developers treat vague or inflated claims as unverifiable marketing; specific numbers and runnable code convert better on developer-tool pages. |
| Show code early. | Developers look for syntax before prose. |
| Admit where others win (Rust's JSON speed, Axum's plain-text speed) and that this is a preview. | Honest limits make the rest believable. Hiding them breaks trust with a skeptical reader. |
| One main action per section, visually dominant (lime button). | Fewer competing choices make the next step obvious (Hick's law; single-CTA guidance). |
| Keep methodology, but in footnotes and expandable tables, not in the way. | Readers who check details can; everyone else keeps scanning. |
| Never state anything we haven't measured or run. Benchmark figures come from the linked reports; code on the page must compile with the current release. | Accuracy is the whole pitch. |

## Voice

Friendly, direct, a little confident; never hype. Write like a capable
colleague explaining something to you over coffee.

- Yes: "Fastc catches mistakes before your program runs."
- No: "Leveraging a revolutionary type system for seamless safety."

## Sources

- Nielsen Norman Group, [F-shaped pattern of reading on the web](https://www.nngroup.com/articles/F-shaped-pattern-reading-web-content/)
- PlainLanguage.gov, [Writing for the web](https://www.plainlanguage.gov/guidelines/web)
- Processing fluency: [Wikipedia overview](https://en.wikipedia.org/wiki/Processing_fluency); Schwarz, [Fluency, beauty and truth](https://dornsife.usc.edu/norbert-schwarz/wp-content/uploads/sites/231/2023/12/18_ch_Schwarz_Fluency_beauty_truth.pdf)
- Evil Martians, [Developer tool copywriting clichés](https://evilmartians.com/chronicles/hey-developer-tool-teams-dont-copy-these-copywriting-cliches)
- Instruqt, [Why developers don't trust marketing](https://instruqt.com/blog/why-developers-dont-trust-marketing-and-what-you-can-do-about-it)
- Unbounce, [Choice and conversion rates](https://unbounce.com/conversion-rate-optimization/psychology-of-choice-conversion-rates/)

Most marketing sources above are practitioner and vendor articles, not
peer-reviewed studies. Treat them as guidance and test changes when traffic
allows.
