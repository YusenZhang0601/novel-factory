#!/bin/sh
set -eu

DATA_DIR="${NOVEL_FACTORY_DATA_DIR:-/data}"
SEED_DIR="${NOVEL_FACTORY_CONFIG_SEED_DIR:-/opt/novel-factory/config-templates}"

mkdir -p \
  "${DATA_DIR}/config/prompts" \
  "${DATA_DIR}/config/skills" \
  "${DATA_DIR}/config/genres" \
  "${DATA_DIR}/books" \
  "${DATA_DIR}/reference_library"

# Seed default craft config on first boot without overwriting user customizations.
if [ -d "${SEED_DIR}" ]; then
  if [ ! -f "${DATA_DIR}/config/models.yaml" ] && [ -f "${SEED_DIR}/models.example.yaml" ]; then
    cp "${SEED_DIR}/models.example.yaml" "${DATA_DIR}/config/models.yaml"
  fi

  if [ -d "${SEED_DIR}/prompts" ]; then
    for f in "${SEED_DIR}/prompts"/*.md; do
      [ -e "$f" ] || continue
      base="$(basename "$f")"
      [ -f "${DATA_DIR}/config/prompts/${base}" ] || cp "$f" "${DATA_DIR}/config/prompts/${base}"
    done
  fi

  if [ -d "${SEED_DIR}/genres" ]; then
    for f in "${SEED_DIR}/genres"/*.toml; do
      [ -e "$f" ] || continue
      base="$(basename "$f")"
      [ -f "${DATA_DIR}/config/genres/${base}" ] || cp "$f" "${DATA_DIR}/config/genres/${base}"
    done
  fi

  if [ -d "${SEED_DIR}/skills" ]; then
    for d in "${SEED_DIR}/skills"/*; do
      [ -d "$d" ] || continue
      name="$(basename "$d")"
      if [ ! -d "${DATA_DIR}/config/skills/${name}" ]; then
        cp -R "$d" "${DATA_DIR}/config/skills/${name}"
      fi
    done
  fi
fi

exec "$@"
