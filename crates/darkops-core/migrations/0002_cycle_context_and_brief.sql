-- Migration 0002: Adiciona brief do ciclo e rastreamento de limpeza de contexto por ciclo
ALTER TABLE jobs ADD COLUMN brief TEXT;
ALTER TABLE jobs ADD COLUMN context_cleared INTEGER NOT NULL DEFAULT 0;
ALTER TABLE jobs ADD COLUMN context_cleared_at TEXT;
