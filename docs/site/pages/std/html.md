Build HTML that is safe by construction. An `Html` value can only be made by functions that escape their text, so user input never becomes markup; there is no way to insert raw HTML.

- `text`, `p`, `h1`, `div`, `link`, `page` and the other element functions build fragments; `render` gives the markup.
- `local_url` admits only same-site paths for links and images.
- The `ui_…` functions are what the compiler's [declarative views](../language/views.html) are built on; programs normally write views rather than calling them.
