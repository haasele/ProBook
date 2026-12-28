# Execution

`run.py` starts code blocks and citations. It is not a sandbox. The interface asks for consent beforehand.

## Two kinds

- **Python blocks** from notes share one long-lived process and with it their variables.
- **Everything else** runs on its own: other languages, citations and Python with its own package header.

![[probook:backend/probook/run.py::Runner.run]]

## Which packages does a citation get?

A citation runs in the project its file belongs to. From its folder upwards, the first match wins:

![[probook:backend/probook/run.py::_uv]]

`--frozen` and `--no-project` keep uv from creating a `uv.lock` in someone's project. For the same reason, bun runs with `--no-install`.

## Stopping

![[probook:backend/probook/run.py::_kill]]

Every run gets a session of its own. So the signal also reaches processes that the code itself started. `Runner.reset` takes no lock on purpose, otherwise it couldn't stop a block that hangs.

## Explanations instead of riddles

A cited part is often not a complete program. Instead of an empty output, you then see the reason:

![[probook:backend/probook/api.py::_explain]]

## Trust

Consent is remembered for exactly this code in exactly this place. If one line changes, ProBook asks again.

![[probook:crates/app/src/output.rs::trust_key]]
