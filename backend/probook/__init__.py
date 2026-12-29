import os

# An installed ProBook keeps its Python environment outside of the package (platform.rs). uv calls
# for the person's own projects must not end up in there.
if os.environ.pop("PROBOOK_PACKAGE", None):
    for _name in ("UV_PROJECT_ENVIRONMENT", "PYTHONPYCACHEPREFIX"):
        os.environ.pop(_name, None)
