FROM python:3.14-slim
WORKDIR /app
ENV PYTHONUNBUFFERED=1 SECRET_KEY=only-for-the-benchmark
COPY requirements.txt ./
RUN pip install --no-cache-dir -r requirements.txt \
  && python -c "import django; print(django.__version__)" > /version
COPY bench bench
RUN python -m compileall -q bench
# Two workers for each core and one more, as the documentation of Gunicorn says.
CMD ["gunicorn", "bench.wsgi", "--bind", "0.0.0.0:8080", "--workers", "3", "--threads", "2", "--log-level", "error"]
