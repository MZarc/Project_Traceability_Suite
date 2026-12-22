import { useEffect, useMemo, useRef } from 'react';
import { motion, AnimatePresence } from 'framer-motion';
import { X, AlertTriangle, BarChart3, ShieldCheck, Activity, Zap, Layers } from 'lucide-react';

interface StageStructureItem {
  name: string;
  sub: readonly string[];
  display?: string;
}

interface Project {
  id?: number | string;
  sr_no: string;
  customer: string;
  project_name: string;
  qty: number;
  priority: string;
  due_date: string;
  completion_date: string;
  remarks: string;
  status?: string;
  stages: Record<string, any>;
  created_at?: string;
}

interface ProjectAnalyticsModalProps {
  project: Project | null;
  onClose: () => void;
  stageStructure: readonly StageStructureItem[];
}

const MOTION_EASE: [number, number, number, number] = [0.22, 1, 0.36, 1];

// Fixed day-column width for the Gantt canvas: long periods scroll sideways
// instead of squashing every bar into the same pixels.
const GANTT_DAY_PX = 28;
// Width of the frozen stage-name column; also the bar-position offset inside
// the scrolling canvas. Keep in sync with the w-[220px] classes below.
const GANTT_STAGE_COL_PX = 220;

function parseDate(dateStr: string | null | undefined): Date | null {
  if (!dateStr || dateStr === '---' || dateStr.trim() === '') return null;
  
  const parts = dateStr.trim().split('-');
  if (parts.length === 3) {
    if (parts[0].length === 4) {
      const d = new Date(parseInt(parts[0]), parseInt(parts[1]) - 1, parseInt(parts[2]));
      return isNaN(d.getTime()) ? null : d;
    } else if (parts[2].length === 4) {
      const d = new Date(parseInt(parts[2]), parseInt(parts[1]) - 1, parseInt(parts[0]));
      return isNaN(d.getTime()) ? null : d;
    }
  }
  
  const d = new Date(dateStr);
  return isNaN(d.getTime()) ? null : d;
}

function formatDateDisplay(d: Date | null): string {
  if (!d) return 'Not Set';
  return d.toLocaleDateString('en-GB', { day: '2-digit', month: 'short', year: 'numeric' });
}

function getDaysDifference(start: Date, end: Date): number {
  const diffTime = Math.abs(end.getTime() - start.getTime());
  return Math.ceil(diffTime / (1000 * 60 * 60 * 24));
}

const DAY_MS = 86_400_000;

function startOfDay(d: Date): Date {
  const c = new Date(d);
  c.setHours(0, 0, 0, 0);
  return c;
}

function addDays(d: Date, n: number): Date {
  return new Date(d.getTime() + n * DAY_MS);
}

/** Signed day difference (b - a); the Gantt needs direction, not magnitude. */
function daysBetween(a: Date, b: Date): number {
  return Math.round((startOfDay(b).getTime() - startOfDay(a).getTime()) / DAY_MS);
}

export default function ProjectAnalyticsModal({ project, onClose, stageStructure }: ProjectAnalyticsModalProps) {
  const stageAnalytics = useMemo(() => {
    if (!project) return null;

    let completedCount = 0;
    let runningCount = 0;
    let pendingCount = 0;
    let overdueCount = 0;
    let naCount = 0;

    const stagesData = stageStructure.map((stg) => {
      const statusRaw = String(project.stages[`${stg.name}_status`] || 'Pending').trim();
      const statusLower = statusRaw.toLowerCase();

      let startDateStr = '';
      let dueDateStr = '';
      let doneDateStr = '';

      for (const sub of stg.sub) {
        const key = `${stg.name}_${sub}`;
        const val = String(project.stages[key] || '');
        const subLower = sub.toLowerCase();

        if (subLower.includes('start') || subLower.includes('plan')) {
          startDateStr = val;
        } else if (subLower.includes('due')) {
          dueDateStr = val;
        } else if (subLower.includes('done') || subLower.includes('completion')) {
          doneDateStr = val;
        }
      }

      const startDate = parseDate(startDateStr);
      const dueDate = parseDate(dueDateStr);
      const doneDate = parseDate(doneDateStr);

      let durationDays = 0;
      if (startDate && doneDate) {
        durationDays = getDaysDifference(startDate, doneDate);
      } else if (startDate && dueDate) {
        durationDays = getDaysDifference(startDate, dueDate);
      } else if (startDate) {
        durationDays = getDaysDifference(startDate, new Date());
      }

      let isOverdue = false;
      let delayDays = 0;
      if (dueDate) {
        const compareTarget = doneDate || new Date();
        if (compareTarget > dueDate && statusLower !== 'done' && statusLower !== 'n/a' && statusLower !== 'na') {
          isOverdue = true;
          delayDays = getDaysDifference(dueDate, compareTarget);
        }
      }

      let normalizedStatus: 'DONE' | 'RUNNING' | 'PENDING' | 'OVERDUE' | 'N/A' | 'ON HOLD' = 'PENDING';
      if (statusLower === 'done' || statusLower === 'completed') {
        normalizedStatus = 'DONE';
        completedCount++;
      } else if (statusLower === 'n/a' || statusLower === 'na') {
        normalizedStatus = 'N/A';
        naCount++;
      } else if (statusLower === 'running') {
        normalizedStatus = isOverdue ? 'OVERDUE' : 'RUNNING';
        if (isOverdue) overdueCount++; else runningCount++;
      } else if (statusLower === 'on hold') {
        normalizedStatus = 'ON HOLD';
        pendingCount++;
      } else {
        normalizedStatus = isOverdue ? 'OVERDUE' : 'PENDING';
        if (isOverdue) overdueCount++; else pendingCount++;
      }

      // What the Gantt actually draws for this stage. A bar exists only with a
      // start date and a non-N/A status; a due date earlier than the start is a
      // stale entry that draws nothing, so it never defines barEnd either.
      let barStart: Date | null = null;
      let barEnd: Date | null = null;
      if (startDate && normalizedStatus !== 'N/A') {
        barStart = startDate;
        const validDue = dueDate && dueDate >= startDate ? dueDate : null;
        const endDay = normalizedStatus === 'DONE'
          ? (doneDate ?? validDue ?? startDate)
          : normalizedStatus === 'RUNNING'
            ? new Date()
            : (validDue ?? doneDate ?? new Date());
        barEnd = startOfDay(endDay);
        if (barEnd < startOfDay(startDate)) barEnd = startOfDay(startDate);
      }

      return {
        name: stg.name,
        status: normalizedStatus,
        startDate,
        dueDate,
        doneDate,
        barStart,
        barEnd,
        durationDays,
        isOverdue,
        delayDays,
        note: String(project.stages[`${stg.name}_remarks`] || project.stages[`${stg.name}_note`] || '')
      };
    });

    const activeStagesCount = stageStructure.length - naCount;
    const progressPercent = activeStagesCount > 0 
      ? Math.min(100, Math.round((completedCount / activeStagesCount) * 100))
      : 0;

    // Metric 1: Current Department & Phase Age
    const currentActiveStage = stagesData.find(s => s.status !== 'DONE' && s.status !== 'N/A');
    const currentDepartment = currentActiveStage ? currentActiveStage.name : 'Completed All Stages';

    let phaseAgeDays = 0;
    if (currentActiveStage && currentActiveStage.startDate) {
      phaseAgeDays = getDaysDifference(currentActiveStage.startDate, new Date());
    }

    // Metric 3: Average Stage Velocity
    const completedWithDuration = stagesData.filter(s => s.status === 'DONE' && s.durationDays > 0);
    const avgStageSpeedDays = completedWithDuration.length > 0
      ? (completedWithDuration.reduce((acc, s) => acc + s.durationDays, 0) / completedWithDuration.length).toFixed(1)
      : null;

    return {
      stages: stagesData,
      progressPercent,
      completedCount,
      runningCount,
      pendingCount,
      overdueCount,
      naCount,
      currentDepartment,
      phaseAgeDays,
      avgStageSpeedDays
    };
  }, [project, stageStructure]);

  // Shared time scale for the Gantt: every stage bar sits on the same date
  // axis at a fixed pixel width per day, so bars line up across rows and long
  // periods scroll horizontally instead of squashing.
  const gantt = useMemo(() => {
    if (!stageAnalytics) return null;
    const today = startOfDay(new Date());
    const hasLiveWork = stageAnalytics.stages.some((s) => s.status === 'RUNNING' || s.status === 'OVERDUE');
    // The axis spans only what the chart draws: bars (start -> due/done/today)
    // and overdue slips. Dates of stages without a bar (N/A or not scheduled),
    // and stale due dates that precede their own start, draw nothing - so they
    // must not stretch the timeline across months of empty space.
    let earliest: Date | null = null;
    let latest: Date | null = null;
    const consider = (d: Date) => {
      if (!earliest || d < earliest) earliest = d;
      if (!latest || d > latest) latest = d;
    };
    for (const stg of stageAnalytics.stages) {
      if (!stg.barStart) continue;
      consider(stg.barStart);
      if (stg.status === 'RUNNING') continue; // its bar ends "now"; the today extension below covers it
      if (stg.dueDate && stg.dueDate >= stg.barStart) consider(stg.dueDate);
      if (stg.doneDate && stg.doneDate >= stg.barStart) consider(stg.doneDate);
    }
    const latestDay = latest ?? today;
    // Extend to today only while work is actually live, so finished projects
    // don't get their bars squashed against a far-away present.
    const endRaw = hasLiveWork && today > latestDay ? today : latestDay;
    const rangeStart = addDays(earliest ?? today, -2);
    const rangeEnd = addDays(endRaw, 3);
    const totalDays = Math.max(7, daysBetween(rangeStart, rangeEnd));

    const canvasPx = totalDays * GANTT_DAY_PX;
    const step = totalDays <= 16 ? 2 : totalDays <= 48 ? 7 : totalDays <= 130 ? 14 : 30;
    const ticks: { label: string; px: number }[] = [];
    for (let d = 0; d <= totalDays; d += step) {
      ticks.push({
        label: addDays(rangeStart, d).toLocaleDateString('en-GB', { day: '2-digit', month: 'short' }),
        px: d * GANTT_DAY_PX,
      });
    }

    const clamp = (p: number) => Math.min(canvasPx, Math.max(0, p));
    const pos = (d: Date) => clamp(daysBetween(rangeStart, d) * GANTT_DAY_PX);
    const todayPx = today >= rangeStart && today <= rangeEnd ? pos(today) : null;

    return { rangeStart, rangeEnd, totalDays, canvasPx, ticks, todayPx, today, pos, clamp };
  }, [stageAnalytics]);

  const scrollRef = useRef<HTMLDivElement | null>(null);
  const autoScrolledForRef = useRef<string | null>(null);

  // Open centered on the present: the live edge is what matters first, and
  // long histories stay reachable by scrolling left.
  useEffect(() => {
    if (!project || !gantt) return;
    const key = String(project.id ?? project.project_name ?? '');
    if (autoScrolledForRef.current === key) return;
    autoScrolledForRef.current = key;
    const el = scrollRef.current;
    if (!el || gantt.todayPx === null) return;
    el.scrollLeft = Math.max(0, gantt.todayPx - (el.clientWidth - GANTT_STAGE_COL_PX) / 2);
  }, [project, gantt]);

  if (!project || !stageAnalytics || !gantt) return null;

  // Keep edge tick labels inside the canvas: left-aligned at the start,
  // right-aligned near the end, centered everywhere else.
  const tickAlign = (px: number) =>
    px === 0 ? 'translate-x-0' : gantt.canvasPx - px < 48 ? '-translate-x-full' : '-translate-x-1/2';

  return (
    <AnimatePresence>
      <div className="dialog-backdrop fixed inset-0 z-[5000] flex items-center justify-center bg-slate-950/80 p-4 sm:p-6 backdrop-blur-md overflow-y-auto">
        <motion.div
          initial={{ scale: 0.94, opacity: 0, y: 16 }}
          animate={{ scale: 1, opacity: 1, y: 0 }}
          exit={{ scale: 0.94, opacity: 0, y: 12 }}
          transition={{ duration: 0.2, ease: MOTION_EASE }}
          className="dialog-panel relative w-full max-w-5xl my-auto overflow-hidden rounded-3xl border border-slate-700/60 bg-[#0b1626] shadow-2xl text-slate-100 flex flex-col max-h-[90vh]"
        >
          {/* ────── MODAL HEADER ────── */}
          <div className="relative border-b border-slate-800 bg-gradient-to-r from-[#0d1c30] via-[#0f243d] to-[#0d1c30] px-5 py-4 shrink-0">
            <div className="flex items-start justify-between gap-4">
              <div className="space-y-1 min-w-0">
                <div className="flex items-center gap-2 flex-wrap">
                  <span className="inline-flex items-center gap-1.5 rounded-full bg-emerald-500/10 px-3 py-0.5 text-[10px] font-black uppercase tracking-widest text-emerald-400 border border-emerald-500/20">
                    <Activity className="h-3 w-3" /> Live Analytics
                  </span>
                  <span className="rounded-md bg-slate-800 px-2.5 py-0.5 text-[10px] font-bold text-slate-400 uppercase tracking-wider">
                    SR: {project.sr_no || 'NA'}
                  </span>
                  <span className="rounded-md bg-sky-500/10 px-2.5 py-0.5 text-[10px] font-bold text-sky-400 uppercase tracking-wider border border-sky-500/20">
                    Qty: {project.qty}
                  </span>
                  <span className="rounded-md bg-amber-500/10 px-2.5 py-0.5 text-[10px] font-bold text-amber-400 uppercase tracking-wider border border-amber-500/20">
                    Priority: {project.priority || 'Normal'}
                  </span>
                </div>
                <h2 className="text-2xl font-black text-white tracking-tight flex items-center gap-3">
                  <span>{project.project_name}</span>
                  <span className="text-sm font-semibold text-slate-400">({project.customer || 'No Customer'})</span>
                </h2>
              </div>

              <button
                type="button"
                onClick={onClose}
                className="rounded-xl border border-white/10 bg-white/5 p-2 text-slate-400 hover:bg-white/10 hover:text-white transition-all cursor-pointer shrink-0"
                title="Close Analytics"
              >
                <X className="h-5 w-5" />
              </button>
            </div>

            {/* ────── EXECUTIVE METRICS BAR ────── */}
            <div className="grid grid-cols-2 sm:grid-cols-4 gap-3 mt-5">
              {/* Progress Metric */}
              <div className="rounded-2xl border border-white/5 bg-slate-900/60 p-3.5 backdrop-blur-sm">
                <p className="text-[10px] font-bold uppercase tracking-widest text-slate-400">Overall Progress</p>
                <div className="flex items-baseline justify-between mt-1">
                  <span className="text-xl font-black text-emerald-400">{stageAnalytics.progressPercent}%</span>
                  <span className="text-[11px] font-semibold text-slate-400">{stageAnalytics.completedCount}/{stageStructure.length - stageAnalytics.naCount} Stages</span>
                </div>
                <div className="mt-2 h-1.5 w-full overflow-hidden rounded-full bg-slate-800">
                  <div 
                    className="h-full rounded-full bg-gradient-to-r from-emerald-500 to-teal-400 transition-all duration-500" 
                    style={{ width: `${stageAnalytics.progressPercent}%` }}
                  />
                </div>
              </div>

              {/* Metric 1: Current Department & Phase Age */}
              <div className="rounded-2xl border border-white/5 bg-slate-900/60 p-3.5 backdrop-blur-sm">
                <p className="text-[10px] font-bold uppercase tracking-widest text-slate-400 flex items-center gap-1">
                  <Layers className="h-3 w-3 text-sky-400" /> Current Department
                </p>
                <p className="text-sm font-black text-sky-300 mt-1 truncate">
                  {stageAnalytics.currentDepartment}
                </p>
                <p className="text-[10px] font-semibold text-slate-400 mt-0.5">
                  {stageAnalytics.phaseAgeDays > 0 ? `${stageAnalytics.phaseAgeDays} Days in Phase` : 'Stage In-Progress'}
                </p>
              </div>

              {/* Metric 3: Average Stage Speed */}
              <div className="rounded-2xl border border-white/5 bg-slate-900/60 p-3.5 backdrop-blur-sm">
                <p className="text-[10px] font-bold uppercase tracking-widest text-slate-400 flex items-center gap-1">
                  <Zap className="h-3 w-3 text-amber-400" /> Avg Stage Speed
                </p>
                <p className="text-sm font-black text-amber-300 mt-1">
                  {stageAnalytics.avgStageSpeedDays ? `${stageAnalytics.avgStageSpeedDays} Days / Stage` : 'N/A'}
                </p>
                <p className="text-[10px] font-semibold text-slate-400 mt-0.5">
                  Based on {stageAnalytics.completedCount} Completed Stages
                </p>
              </div>

              {/* SLA Health */}
              <div className="rounded-2xl border border-white/5 bg-slate-900/60 p-3.5 backdrop-blur-sm">
                <p className="text-[10px] font-bold uppercase tracking-widest text-slate-400">SLA & Delay Health</p>
                <div className="flex items-center gap-1.5 mt-1.5">
                  {stageAnalytics.overdueCount > 0 ? (
                    <>
                      <AlertTriangle className="h-4 w-4 text-rose-400 shrink-0" />
                      <span className="text-sm font-black text-rose-400">{stageAnalytics.overdueCount} Delayed Stages</span>
                    </>
                  ) : (
                    <>
                      <ShieldCheck className="h-4 w-4 text-emerald-400 shrink-0" />
                      <span className="text-sm font-black text-emerald-400">100% On Schedule</span>
                    </>
                  )}
                </div>
              </div>
            </div>
          </div>

          {/* ────── MODAL BODY: GANTT CHART ────── */}
          <div className="flex-1 overflow-y-auto p-5 sm:p-6 space-y-3">
            <div className="flex items-center justify-between gap-4 flex-wrap">
              <div>
                <h3 className="text-base font-bold text-white flex items-center gap-2">
                  <BarChart3 className="h-4 w-4 text-emerald-400" />
                  <span>Manufacturing Stage Gantt Timeline</span>
                </h3>
                <p className="text-xs text-slate-400">Every bar sits on one shared date scale. Scroll the timeline sideways; hover a stage for its recorded dates and notes.</p>
              </div>
              <div className="flex items-center gap-3 text-[10px] font-semibold text-slate-400 flex-wrap">
                <span className="flex items-center gap-1.5"><span className="h-2 w-2 rounded-full bg-emerald-500" /> Done</span>
                <span className="flex items-center gap-1.5"><span className="h-2 w-2 rounded-full bg-sky-500" /> Running</span>
                <span className="flex items-center gap-1.5"><span className="h-2 w-2 rounded-full bg-amber-500" /> Pending</span>
                <span className="flex items-center gap-1.5"><span className="h-2 w-2 rounded-full bg-rose-500" /> Overdue</span>
                <span className="flex items-center gap-1.5">
                  <span className="h-2.5 w-4 rounded-sm" style={{ background: 'repeating-linear-gradient(45deg, rgba(251,113,133,0.6) 0 3px, rgba(251,113,133,0.15) 3px 6px)' }} /> Slip
                </span>
                <span className="flex items-center gap-1.5"><span className="h-3 border-l border-dashed border-rose-400" /> Today</span>
              </div>
            </div>

            {/* Horizontally scrollable canvas; the stage column stays frozen via sticky cells. */}
            <div ref={scrollRef} className="overflow-x-auto rounded-2xl border border-slate-800 bg-slate-900/40">
              <div style={{ minWidth: GANTT_STAGE_COL_PX + gantt.canvasPx }}>
                {/* Date axis */}
                <div className="flex items-stretch border-b border-slate-700/60 bg-slate-950/70">
                  <div className="sticky left-0 z-20 w-[220px] shrink-0 px-3 flex items-center text-[9px] font-black uppercase tracking-[0.18em] text-slate-500 bg-[#050b16]">Stage</div>
                  <div className="relative flex-1 h-9 min-w-0">
                    {gantt.ticks.map((t) => (
                      <span key={`tick-${t.px}`} className={`absolute top-1.5 text-[9px] font-bold text-slate-400 whitespace-nowrap ${tickAlign(t.px)}`} style={{ left: t.px }}>
                        {t.label}
                      </span>
                    ))}
                    {gantt.todayPx !== null && (
                      <span className={`absolute bottom-0.5 text-[8px] font-black tracking-[0.2em] text-rose-400 ${tickAlign(gantt.todayPx)}`} style={{ left: gantt.todayPx }}>
                        TODAY
                      </span>
                    )}
                  </div>
                </div>

                {/* Gridlines behind, stage rows on top — both share the same track geometry */}
                <div className="relative">
                  <div className="pointer-events-none absolute inset-0 flex">
                    <div className="w-[220px] shrink-0" />
                    <div className="relative flex-1 min-w-0">
                      {gantt.ticks.map((t) => (
                        <div key={`grid-${t.px}`} className="absolute top-0 bottom-0 w-px bg-slate-800/70" style={{ left: t.px }} />
                      ))}
                      {gantt.todayPx !== null && (
                        <div className="absolute top-0 bottom-0 w-px border-l border-dashed border-rose-400/80" style={{ left: gantt.todayPx }} />
                      )}
                    </div>
                  </div>

                  {stageAnalytics.stages.map((stg, idx) => {
                    let badgeBg = 'bg-amber-500/10 text-amber-400 border-amber-500/20';
                    let barBg = 'bg-gradient-to-r from-amber-600 to-amber-400';
                    let statusLabel = 'PENDING';

                    if (stg.status === 'DONE') {
                      badgeBg = 'bg-emerald-500/10 text-emerald-400 border-emerald-500/20';
                      barBg = 'bg-gradient-to-r from-emerald-600 to-emerald-400';
                      statusLabel = 'DONE';
                    } else if (stg.status === 'RUNNING') {
                      badgeBg = 'bg-sky-500/10 text-sky-400 border-sky-500/20';
                      barBg = 'bg-gradient-to-r from-sky-600 to-sky-400';
                      statusLabel = 'RUNNING';
                    } else if (stg.status === 'OVERDUE') {
                      badgeBg = 'bg-rose-500/10 text-rose-400 border-rose-500/20';
                      barBg = 'bg-gradient-to-r from-rose-600 to-rose-400';
                      statusLabel = 'OVERDUE';
                    } else if (stg.status === 'N/A') {
                      badgeBg = 'bg-slate-800/50 text-slate-500 border-slate-700/50';
                      barBg = '';
                      statusLabel = 'N/A';
                    } else if (stg.status === 'ON HOLD') {
                      badgeBg = 'bg-rose-500/10 text-rose-300 border-rose-500/20';
                      barBg = 'bg-rose-900/70';
                      statusLabel = 'ON HOLD';
                    }

                    // Bar geometry on the shared axis: barStart/barEnd from the
                    // stage analysis encode exactly what gets drawn. The overdue
                    // slip (due -> today) gets its own hatched segment, but only
                    // when the due date is valid (not before the start).
                    let bar: { left: number; width: number; endPx: number } | null = null;
                    let slip: { left: number; width: number; endPx: number } | null = null;
                    let durDays = 0;
                    if (stg.barStart && stg.barEnd) {
                      const s = stg.barStart;
                      const e = stg.barEnd;
                      const eClamped = e > gantt.rangeEnd ? gantt.rangeEnd : e;
                      const leftPx = gantt.pos(s);
                      const rightPx = gantt.pos(eClamped);
                      durDays = Math.max(1, daysBetween(s, e));
                      bar = { left: leftPx, width: Math.max(8, Math.min(rightPx - leftPx, gantt.canvasPx - leftPx)), endPx: rightPx };
                      const dueDay = stg.status === 'OVERDUE' && stg.dueDate && stg.dueDate >= s ? startOfDay(stg.dueDate) : null;
                      if (dueDay && gantt.today > dueDay) {
                        const slipStart = gantt.pos(dueDay);
                        const slipEnd = gantt.pos(gantt.today > gantt.rangeEnd ? gantt.rangeEnd : gantt.today);
                        if (slipEnd > slipStart) slip = { left: slipStart, width: Math.max(6, slipEnd - slipStart), endPx: slipEnd };
                      }
                    }
                    const lastEndPx = slip ? slip.endPx : bar ? bar.endPx : 0;
                    const totalWidthPx = bar ? lastEndPx - bar.left : 0;
                    const labelInside = totalWidthPx >= 40;

                    const tip = [
                      `Start: ${formatDateDisplay(stg.startDate)}`,
                      `Due: ${formatDateDisplay(stg.dueDate)}`,
                      stg.doneDate ? `Done: ${formatDateDisplay(stg.doneDate)}` : null,
                      stg.isOverdue && stg.delayDays > 0 ? `Delayed by ${stg.delayDays} days` : null,
                      stg.note ? `Note: ${stg.note}` : null,
                    ].filter(Boolean).join('  •  ');

                    return (
                      <div key={stg.name} title={tip} className="group relative flex items-center border-b border-slate-800/50 last:border-b-0 hover:bg-slate-800/30 transition-colors">
                        {/* Frozen stage cell: opaque bg hides bars scrolling underneath. */}
                        <div className="sticky left-0 z-10 w-[220px] shrink-0 px-3 py-1 flex items-center gap-2 min-w-0 bg-[#0d1628] group-hover:bg-[#121c2e] transition-colors">
                          <span className="text-[9px] font-black text-slate-600 tabular-nums shrink-0">#{idx + 1}</span>
                          <span className={`text-[11px] font-bold truncate ${stg.status === 'N/A' ? 'text-slate-500' : 'text-white'}`}>{stg.name}</span>
                          <span className={`ml-auto shrink-0 inline-flex items-center rounded border px-1.5 py-px text-[8px] font-black tracking-wider uppercase ${badgeBg}`}>
                            {statusLabel}
                          </span>
                        </div>

                        <div className="relative flex-1 h-9 min-w-0">
                          {bar && (
                            <div
                              className={`absolute top-1/2 -translate-y-1/2 h-3.5 rounded-[5px] shadow-sm ${barBg}`}
                              style={{ left: bar.left, width: bar.width }}
                            >
                              {stg.status === 'RUNNING' && (
                                <span className="absolute -right-1 top-1/2 -translate-y-1/2 h-1.5 w-1.5 rounded-full bg-sky-300 animate-pulse" />
                              )}
                            </div>
                          )}
                          {slip && (
                            <div
                              className="absolute top-1/2 -translate-y-1/2 h-3.5 rounded-r-[5px]"
                              style={{
                                left: slip.left,
                                width: slip.width,
                                background: 'repeating-linear-gradient(45deg, rgba(251,113,133,0.55) 0px, rgba(251,113,133,0.55) 5px, rgba(251,113,133,0.15) 5px, rgba(251,113,133,0.15) 10px)',
                              }}
                            />
                          )}
                          {bar && (
                            labelInside ? (
                              <span
                                className="absolute top-1/2 -translate-y-1/2 pr-1.5 text-right text-[8px] font-black text-white/90 drop-shadow whitespace-nowrap"
                                style={{ left: bar.left, width: totalWidthPx }}
                              >
                                {durDays}d
                              </span>
                            ) : (
                              <span
                                className="absolute top-1/2 -translate-y-1/2 text-[8px] font-black text-slate-400 whitespace-nowrap"
                                style={{ left: Math.min(lastEndPx + 6, Math.max(0, gantt.canvasPx - 34)) }}
                              >
                                {durDays}d
                              </span>
                            )
                          )}
                          {!bar && stg.status !== 'N/A' && (
                            <span className="absolute left-2 top-1/2 -translate-y-1/2 text-[9px] italic text-slate-600">not scheduled</span>
                          )}
                        </div>
                      </div>
                    );
                  })}
                </div>
              </div>
            </div>
          </div>

          {/* ────── MODAL FOOTER ────── */}
          <div className="border-t border-slate-800 bg-[#0d1c30] px-6 sm:px-8 py-4 flex items-center justify-between shrink-0">
            <p className="text-xs font-semibold text-slate-400">
              Project Remarks: <span className="text-slate-200">{project.remarks || 'No remarks added.'}</span>
            </p>
            <button
              type="button"
              onClick={onClose}
              className="rounded-xl bg-emerald-500 px-6 py-2.5 text-xs font-black text-slate-950 shadow-lg shadow-emerald-500/20 hover:bg-emerald-400 active:scale-95 transition-all cursor-pointer"
            >
              Close Window
            </button>
          </div>
        </motion.div>
      </div>
    </AnimatePresence>
  );
}