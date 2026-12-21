FROM python:3.12-slim-bookworm
WORKDIR /app
ENV UV_PYTHON_DOWNLOADS=never UV_COMPILE_BYTECODE=1 PYTHONUNBUFFERED=1
COPY pyproject.toml uv.lock ./
# uv is mounted for this step only: the image keeps the dependencies, not the tool.
RUN --mount=from=ghcr.io/astral-sh/uv:0.11.30,source=/uv,target=/bin/uv \
    uv sync --locked --no-dev --no-install-project
COPY devflow_agent ./devflow_agent
USER 10001:10001
CMD ["/app/.venv/bin/python", "-m", "devflow_agent.worker"]
