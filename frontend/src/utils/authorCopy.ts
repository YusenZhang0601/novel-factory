import type { DiagnosticIssue, ForeshadowRecord, LocationNode } from '@/types/api';

/**
 * Plain-Chinese humanization helpers for 『作家极简模式』(Author Mode).
 * Strictly hides internal solver codes, world_time floats, raw IDs, and engineering jargon.
 */

export function formatChineseWordCount(words: number | undefined): string {
  const n = Math.max(0, Math.round(words || 0));
  if (n >= 10_000) {
    return `${(n / 10_000).toFixed(1)} 万字`;
  }
  return `${n.toLocaleString('zh-CN')} 字`;
}

export function slugifyBookTitle(title: string): string {
  const ascii = title
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '_')
    .replace(/^_+|_+$/g, '')
    .slice(0, 24);
  const stamp = Date.now().toString(36).slice(-5);
  return ascii ? `${ascii}_${stamp}` : `book_${stamp}`;
}

export interface HumanIssue {
  title: string;
  detail: string;
  suggestion?: string;
  line?: number;
  blocking: boolean;
}

function cleanTechnicalTokens(raw: string): string {
  return raw
    .replace(/\b[A-Z][A-Z0-9_]{3,}\b/g, '')
    .replace(/\bworld_time\s*[=<>:]?\s*[-0-9.]+\b/gi, '当前时间点')
    .replace(/\beffective_time\s*[=<>:]?\s*[-0-9.]+\b/gi, '设定生效时间')
    .replace(/\bt\s*=\s*[-0-9.]+\b/gi, '')
    .replace(/\(\s*\)/g, '')
    .replace(/\s{2,}/g, ' ')
    .trim();
}

export function humanizeDiagnostic(issue: DiagnosticIssue): HumanIssue {
  const code = (issue.code || '').toUpperCase();
  const solver = (issue.solver || '').toLowerCase();

  let title = '逻辑或格式提醒';
  if (code.includes('TELEPORT') || code.includes('CFL') || solver.includes('reachability')) {
    title = '人物赶路时间不够（疑似瞬移）';
  } else if (code.includes('LOOKAHEAD') || code.includes('CONCEPT') || solver.includes('lookahead')) {
    title = '提到了此时尚未出现的事物或机构';
  } else if (code.includes('DEAD') || code.includes('LIVENESS') || code.includes('IMPRISON')) {
    title = '人物生死或行动状态前后矛盾';
  } else if (code.includes('ITEM') || code.includes('DUPLICATE')) {
    title = '关键物件归属冲突';
  } else if (code.includes('SECRET') || code.includes('EPISTEMIC') || solver.includes('epistemic')) {
    title = '角色提前知道了不该知道的秘密';
  } else if (code.includes('AGE') || code.includes('CHRONO')) {
    title = '人物年龄或纪年前后不一致';
  } else if (code.includes('BLANK') || code.includes('152') || code.includes('FORMAT')) {
    title = '段落间存在多余空行';
  } else if (code.includes('EMPTY')) {
    title = '本章正文为空，无法定稿';
  } else if (code.includes('WORD') || code.includes('LENGTH')) {
    title = '本章字数超出常规范围';
  } else if (code.includes('FORBIDDEN') || code.includes('JARGON')) {
    title = '出现了本书禁用词或出戏词汇';
  } else if (code.includes('CLICHE') || code.includes('AI') || code.includes('VARIANCE')) {
    title = '句式略显重复，建议润色节奏';
  } else if (code.includes('DEGEN') || code.includes('TRUNC')) {
    title = '正文疑似出现截断或重复段落';
  } else if (code.includes('POV') || code.includes('STRAND')) {
    title = '视角或叙事节奏平衡提醒';
  }

  const cleanedDetail = cleanTechnicalTokens(issue.message || '');
  const cleanedSuggestion = issue.suggestion ? cleanTechnicalTokens(issue.suggestion) : undefined;

  return {
    title,
    detail: cleanedDetail || title,
    suggestion: cleanedSuggestion,
    line: issue.line,
    blocking: issue.severity === 'blocking',
  };
}

export function resolveChineseLocation(
  locationId: string | undefined,
  nodes: LocationNode[],
): string {
  if (!locationId || !locationId.trim()) return '行踪未明';
  const hit = nodes.find(
    (n) =>
      n.id === locationId ||
      n.name === locationId ||
      (n.aliases ?? []).includes(locationId),
  );
  if (hit?.name) return hit.name;
  // If locationId already contains Chinese characters, display it cleanly
  if (/[\u4e00-\u9fff]/.test(locationId)) return locationId;
  return '暂未标注地点';
}

export function humanizeCharacterStatus(alive: boolean, status?: string, injuries?: string[]): string {
  if (!alive) return '已故';
  const s = (status || '').toLowerCase();
  const base =
    s === '' || s === 'alive' || s === 'active' || s === 'healthy' || s === 'normal'
      ? '安好'
      : s.includes('imprison') || s.includes('jail')
        ? '在押'
        : s.includes('injur') || s.includes('wound')
          ? '负伤'
          : s.includes('missing')
            ? '失踪'
            : /[\u4e00-\u9fff]/.test(status || '')
              ? status!
              : '在场';
  if (injuries && injuries.length > 0) {
    return `${base}（${injuries.join('、')}）`;
  }
  return base;
}

export function humanizeForeshadowStatus(status: ForeshadowRecord['status']): {
  label: string;
  tone: 'amber' | 'accent' | 'jade' | 'muted' | 'crimson';
} {
  switch (status) {
    case 'overdue':
      return { label: '待回收', tone: 'crimson' };
    case 'planted':
      return { label: '待填', tone: 'amber' };
    case 'advanced':
      return { label: '推进中', tone: 'accent' };
    case 'paid_off':
      return { label: '已回收', tone: 'jade' };
    case 'deferred':
    default:
      return { label: '已暂缓', tone: 'muted' };
  }
}
