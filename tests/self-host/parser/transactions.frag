%% file
fn f(db: Db, app: App) {
    transaction db as tx {
        x = 1
    }
    n = transaction read app.db.inner as tx { 2 }
    transaction serializable db as tx {}
    transaction read as tx {}
    transaction(db, tx => 1)
    transaction = 3
    if transaction db as tx { go() }
}
%% block
{
    transaction db tx {}
}
%% block
{
    transaction db as tx
}
%% block
{
    transaction read db.1 as tx {}
}
%% expr
transaction db as tx { a } catch e => 0
%% file
fn g(db: Db, serializable: Db, snapshot: Db) {
    transaction snapshot db as tx {}
    transaction read serializable db.inner as tx { 1 }
    transaction read serializable as tx {}
    transaction snapshot as tx {}
    transaction serializable snapshot as tx {}
    transaction read snapshot as tx {}
}
%% block
{
    transaction read serializable db tx {}
}
