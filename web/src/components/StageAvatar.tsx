import React from 'react';
import type { StageId } from '../types';

export interface StageAgentMeta {
  id: StageId | 'core';
  codename: string;
  role: string;
  bg: string;
  fg: string;
  ring: string;
  accentText: string;
  shape: 'core' | 'square' | 'visor' | 'round' | 'hex';
}

export const STAGE_AGENTS: Record<StageId | 'core', StageAgentMeta> = {
  core: {
    id: 'core',
    codename: 'DARKOPS',
    role: 'Motor DAG · Orquestrador',
    bg: '#a3e635',
    fg: '#0d1208',
    ring: 'rgba(163, 230, 53, 0.35)',
    accentText: 'text-[#a3e635]',
    shape: 'core',
  },
  ideation: {
    id: 'ideation',
    codename: 'RADAR',
    role: 'Mercado & Ideias (Monid + Oráculo)',
    bg: '#c084fc',
    fg: '#1a0b2e',
    ring: 'rgba(192, 132, 252, 0.3)',
    accentText: 'text-purple-300',
    shape: 'square',
  },
  ingest_dossier: {
    id: 'ingest_dossier',
    codename: 'CRAWL',
    role: 'Ingestão Firecrawl & Dossiê',
    bg: '#818cf8',
    fg: '#0f122b',
    ring: 'rgba(129, 140, 248, 0.3)',
    accentText: 'text-indigo-300',
    shape: 'hex',
  },
  script_and_risk: {
    id: 'script_and_risk',
    codename: 'ROSA',
    role: 'Roteiro Opus & Risco Monetização',
    bg: '#f472b6',
    fg: '#2a0818',
    ring: 'rgba(244, 114, 182, 0.3)',
    accentText: 'text-pink-300',
    shape: 'square',
  },
  voice_preview: {
    id: 'voice_preview',
    codename: 'VOX',
    role: 'Prévia de Voz ElevenLabs',
    bg: '#38bdf8',
    fg: '#061f2e',
    ring: 'rgba(56, 189, 248, 0.3)',
    accentText: 'text-sky-300',
    shape: 'visor',
  },
  audio_master: {
    id: 'audio_master',
    codename: 'SONY',
    role: 'Áudio Master & FFmpeg -14 LUFS',
    bg: '#22d3ee',
    fg: '#042228',
    ring: 'rgba(34, 211, 238, 0.3)',
    accentText: 'text-cyan-300',
    shape: 'visor',
  },
  thumbs: {
    id: 'thumbs',
    codename: 'KIARA',
    role: 'Visuais Flow, Vision 512px & Thumbs',
    bg: '#facc15',
    fg: '#291e04',
    ring: 'rgba(250, 204, 21, 0.3)',
    accentText: 'text-yellow-300',
    shape: 'round',
  },
  metadata: {
    id: 'metadata',
    codename: 'CHESS',
    role: 'Títulos, Descrição & CC BY-SA',
    bg: '#a78bfa',
    fg: '#1a0e33',
    ring: 'rgba(167, 139, 250, 0.3)',
    accentText: 'text-violet-300',
    shape: 'square',
  },
  stills_preview: {
    id: 'stills_preview',
    codename: 'BLITZ',
    role: 'Stills & Teste de Animação',
    bg: '#fb923c',
    fg: '#2b1204',
    ring: 'rgba(251, 146, 60, 0.3)',
    accentText: 'text-orange-300',
    shape: 'hex',
  },
  final_render: {
    id: 'final_render',
    codename: 'JUNIN',
    role: 'Render Final & Muxing FFmpeg',
    bg: '#60a5fa',
    fg: '#091b33',
    ring: 'rgba(96, 165, 250, 0.3)',
    accentText: 'text-blue-300',
    shape: 'round',
  },
  publish: {
    id: 'publish',
    codename: 'MARK',
    role: 'Entrega Drive & Fila YouTube',
    bg: '#f97316',
    fg: '#290e02',
    ring: 'rgba(249, 115, 22, 0.3)',
    accentText: 'text-orange-300',
    shape: 'square',
  },
};

export function getStageAgent(stage: string): StageAgentMeta {
  return STAGE_AGENTS[stage as StageId | 'core'] ?? STAGE_AGENTS.core;
}

interface StageAvatarProps {
  stage: StageId | 'core' | string;
  size?: 'xs' | 'sm' | 'md' | 'lg' | 'xl';
  status?: 'online' | 'running' | 'waiting' | 'failed' | 'none';
  badgeCount?: number;
  className?: string;
}

const SIZE_MAP = {
  xs: { box: 'w-5 h-5', radius: 'rounded-[6px]', dot: 'w-2 h-2' },
  sm: { box: 'w-7 h-7', radius: 'rounded-[8px]', dot: 'w-2 h-2' },
  md: { box: 'w-9 h-9', radius: 'rounded-[11px]', dot: 'w-2.5 h-2.5' },
  lg: { box: 'w-11 h-11', radius: 'rounded-[13px]', dot: 'w-3 h-3' },
  xl: { box: 'w-14 h-14', radius: 'rounded-[16px]', dot: 'w-3.5 h-3.5' },
};

export const StageAvatar: React.FC<StageAvatarProps> = ({
  stage,
  size = 'md',
  status = 'none',
  badgeCount,
  className = '',
}) => {
  const meta = getStageAgent(stage);
  const s = SIZE_MAP[size];

  const dotColor =
    status === 'running'
      ? 'bg-[#a3e635]'
      : status === 'waiting'
        ? 'bg-amber-400'
        : status === 'failed'
          ? 'bg-rose-500'
          : status === 'online'
            ? 'bg-[#84cc16]'
            : '';

  return (
    <div className={`relative inline-flex shrink-0 select-none ${className}`}>
      <div
        className={`${s.box} ${s.radius} flex items-center justify-center overflow-hidden`}
        style={{
          backgroundColor: meta.bg,
          boxShadow: `0 4px 14px -4px ${meta.ring}`,
        }}
        title={`${meta.codename} — ${meta.role}`}
      >
        <svg viewBox="0 0 32 32" className="w-[78%] h-[78%]" aria-hidden="true">
          {meta.shape === 'core' && (
            <>
              <rect x="5" y="7" width="22" height="19" rx="6" fill={meta.fg} />
              <rect x="10.5" y="12.5" width="3.5" height="6.5" rx="1.75" fill={meta.bg} />
              <rect x="18" y="12.5" width="3.5" height="6.5" rx="1.75" fill={meta.bg} />
            </>
          )}
          {meta.shape === 'square' && (
            <>
              <rect x="6" y="8" width="20" height="17" rx="5" fill={meta.fg} fillOpacity="0.16" />
              <circle cx="12.5" cy="15.5" r="2.2" fill={meta.fg} />
              <circle cx="19.5" cy="15.5" r="2.2" fill={meta.fg} />
              <path
                d="M12.5 21C14 22.3 18 22.3 19.5 21"
                stroke={meta.fg}
                strokeWidth="2"
                strokeLinecap="round"
                fill="none"
              />
            </>
          )}
          {meta.shape === 'visor' && (
            <>
              <path
                d="M7 14C7 9.5 11 7 16 7C21 7 25 9.5 25 14"
                stroke={meta.fg}
                strokeWidth="2.4"
                strokeLinecap="round"
                fill="none"
              />
              <rect x="6" y="13" width="20" height="10" rx="4.5" fill={meta.fg} />
              <rect x="10" y="16.5" width="4" height="3" rx="1.5" fill={meta.bg} />
              <rect x="18" y="16.5" width="4" height="3" rx="1.5" fill={meta.bg} />
            </>
          )}
          {meta.shape === 'round' && (
            <>
              <circle cx="16" cy="16" r="10.5" fill={meta.fg} fillOpacity="0.12" />
              <circle cx="12.5" cy="14.5" r="2" fill={meta.fg} />
              <circle cx="19.5" cy="14.5" r="2" fill={meta.fg} />
              <circle cx="16" cy="20" r="1.5" fill={meta.fg} fillOpacity="0.7" />
            </>
          )}
          {meta.shape === 'hex' && (
            <>
              <polygon
                points="16,5 25,10.5 25,21.5 16,27 7,21.5 7,10.5"
                fill={meta.fg}
                fillOpacity="0.16"
              />
              <rect x="10.5" y="13.5" width="3.2" height="4.5" rx="1.5" fill={meta.fg} />
              <rect x="18.3" y="13.5" width="3.2" height="4.5" rx="1.5" fill={meta.fg} />
            </>
          )}
        </svg>
      </div>

      {status !== 'none' && (
        <span
          className={`absolute -bottom-0.5 -right-0.5 ${s.dot} rounded-full ${dotColor} ring-2 ring-[#0f110f] ${
            status === 'running' ? 'animate-pulse' : ''
          }`}
        />
      )}

      {typeof badgeCount === 'number' && badgeCount > 0 && (
        <span className="absolute -top-1.5 -left-1.5 min-w-[18px] h-[18px] px-1 rounded-full bg-rose-500 text-white text-[10px] font-bold flex items-center justify-center ring-2 ring-[#0f110f]">
          {badgeCount > 9 ? '9+' : badgeCount}
        </span>
      )}
    </div>
  );
};
