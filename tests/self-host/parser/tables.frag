%% file
type Book(id: int, title: str) table books
type Note(id: int, text: str) sealed table notes json(case: camel)
type Row(id: int)
    table rows
type Plain(table: int, x: int)
type Laid(a: int) layout(c) table laid
type Shape = Round | Square table shapes
fn table(x: int) -> int = x
%% file
type Twice(id: int) table a table b
%% file
type Missing(id: int) table
%% file
type Number(id: int) table 3
%% expr
db.update[Book](id, title: "x", table: 1)
