Safe HTML form posts. An action is an ordinary POST route that reads a form, changes stored data and answers with a 303 redirect, so reloading or going back never repeats it. std.action adds what a form posted with the visitor's cookies needs: forms from other sites are refused, and a signed token tied to the visitor's session is checked.

Place the token with `field` when rendering the form, and read the form with `read` in the handler.
