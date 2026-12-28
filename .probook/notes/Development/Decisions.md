# Decisions

Why ProBook is built this way. If you want to change something, you find here what spoke against it.

## Rust and Python apart

The window should react at once, the backend should be easy to extend. A new command is one Python function. The price is a second process and a few rules that exist twice, see [[Notebook and files]].

## Pipes instead of a network port

Other programs and websites could reach a port, so it would have to be secured. Only the parent program sees pipes.

## Notes as simple files

Markdown in Git outlives ProBook. Other editors, agents and `grep` work without an interface.

## Citations instead of copies

Copied code goes out of date silently. A citation stays current or reports an error. What can still go out of date silently is the text next to it, and that is what the review state is for.

## Symbols before lines

Line numbers change with every line above them. Names rarely change, and when they do, someone should notice.

## No hooks

Git can start other people's code when it is called. ProBook turns that off for its own calls:

![[probook:backend/probook/git.py::Git.run]]

So your own hooks don't run when you commit in ProBook.

## No `unsafe`

The compiler forbids it in our own Rust code:

![[probook:Cargo.toml::workspace.lints.rust]]

## Trash instead of deleting

`trash` stops if there is no trash. An error is better than a lost note.

![[probook:backend/probook/vault.py::trash]]
