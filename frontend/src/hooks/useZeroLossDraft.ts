import { useCallback, useEffect, useRef, useState } from 'react';

export type SaveState = 'saved' | 'dirty' | 'saving' | 'recovered' | 'error';

interface StoredDraft<T> {
  value: T;
  updatedAt: number;
  dirty: boolean;
}

interface QueuedWaiter {
  resolve: () => void;
  reject: (err: unknown) => void;
}

// Per-key single-flight save coordinator shared across hook instances.
// Guarantees every awaited flush resolves ONLY after its queued (or coalesced) task finishes.
interface FlightSlot {
  inFlight: boolean;
  pendingTask: (() => Promise<void>) | null;
  pendingWaiters: QueuedWaiter[];
}

const flightRegistry = new Map<string, FlightSlot>();

function enqueueSingleFlight(key: string, task: () => Promise<void>): Promise<void> {
  let slot = flightRegistry.get(key);
  if (!slot) {
    slot = { inFlight: false, pendingTask: null, pendingWaiters: [] };
    flightRegistry.set(key, slot);
  }

  if (slot.inFlight) {
    slot.pendingTask = task;
    return new Promise<void>((resolve, reject) => {
      slot!.pendingWaiters.push({ resolve, reject });
    });
  }

  const runLoop = (initialTask: () => Promise<void>): Promise<void> => {
    slot!.inFlight = true;
    const drainNext = () => {
      const nextTask = slot!.pendingTask;
      const waiters = slot!.pendingWaiters;
      slot!.pendingTask = null;
      slot!.pendingWaiters = [];

      if (!nextTask) {
        slot!.inFlight = false;
        return;
      }

      void nextTask()
        .then(() => {
          for (const w of waiters) w.resolve();
          drainNext();
        })
        .catch((err) => {
          for (const w of waiters) w.reject(err);
          drainNext();
        });
    };

    return initialTask().then(
      () => {
        drainNext();
      },
      (err) => {
        drainNext();
        throw err;
      },
    );
  };

  return runLoop(task);
}

export interface ZeroLossOptions<T> {
  storageKey: string;
  remoteValue: T;
  remoteReady: boolean;
  readOnly?: boolean;
  debounceMs?: number;
  onSave: (value: T) => Promise<void>;
}

/**
 * Zero-Loss Frontend Draft Hook:
 * - Synchronous localStorage backup on every mutation
 * - Key-isolated debounce timer + key-bound save closure (never bleeds across chapter switches)
 * - Per-key single-flight save queuing whose returned Promise awaits actual completion
 * - pagehide / visibilitychange best-effort flush fallback
 */
export function useZeroLossDraft<T>({
  storageKey,
  remoteValue,
  remoteReady,
  readOnly = false,
  debounceMs = 900,
  onSave,
}: ZeroLossOptions<T>) {
  const fullKey = `nf:draft:${storageKey}`;
  const [value, setValue] = useState<T>(remoteValue);
  const [saveState, setSaveState] = useState<SaveState>('saved');
  const [saveError, setSaveError] = useState<string | null>(null);
  const [hasRecoveredDraft, setHasRecoveredDraft] = useState(false);

  const activeKeyRef = useRef<string>(fullKey);
  const latestValueRef = useRef<T>(remoteValue);
  const latestDirtyRef = useRef<boolean>(false);
  const lastSavedJsonByKeyRef = useRef<Map<string, string>>(new Map());
  const timerRef = useRef<number | null>(null);

  // Track key-bound save function so changing storageKey never invokes the wrong chapter's onSave
  const boundSaveRef = useRef<{ key: string; fn: (val: T) => Promise<void> }>({
    key: fullKey,
    fn: onSave,
  });
  boundSaveRef.current = { key: fullKey, fn: onSave };

  const readBackupFor = useCallback((key: string): StoredDraft<T> | null => {
    try {
      const raw = window.localStorage.getItem(key);
      if (!raw) return null;
      return JSON.parse(raw) as StoredDraft<T>;
    } catch {
      return null;
    }
  }, []);

  const writeBackupFor = useCallback((key: string, next: T, dirty: boolean) => {
    try {
      const entry: StoredDraft<T> = { value: next, updatedAt: Date.now(), dirty };
      window.localStorage.setItem(key, JSON.stringify(entry));
    } catch {
      // Ignore quota errors gracefully
    }
  }, []);

  const clearBackupFor = useCallback((key: string) => {
    try {
      window.localStorage.removeItem(key);
    } catch {
      // ignore
    }
  }, []);

  // Immediately cancel pending debounce timer whenever storageKey changes
  useEffect(() => {
    activeKeyRef.current = fullKey;
    latestDirtyRef.current = false;
    if (timerRef.current !== null) {
      window.clearTimeout(timerRef.current);
      timerRef.current = null;
    }
    return () => {
      if (timerRef.current !== null) {
        window.clearTimeout(timerRef.current);
        timerRef.current = null;
      }
    };
  }, [fullKey]);

  // Sync when storageKey or remoteValue finishes loading
  useEffect(() => {
    if (!remoteReady) return;
    const remoteJson = JSON.stringify(remoteValue);
    lastSavedJsonByKeyRef.current.set(fullKey, remoteJson);

    if (!readOnly) {
      const backup = readBackupFor(fullKey);
      if (backup && backup.dirty && JSON.stringify(backup.value) !== remoteJson) {
        setValue(backup.value);
        latestValueRef.current = backup.value;
        latestDirtyRef.current = true;
        setSaveState('recovered');
        setHasRecoveredDraft(true);
        return;
      }
    }
    setValue(remoteValue);
    latestValueRef.current = remoteValue;
    latestDirtyRef.current = false;
    setSaveState('saved');
    setHasRecoveredDraft(false);
    setSaveError(null);
  }, [fullKey, remoteReady, remoteValue, readOnly, readBackupFor]);

  const flushSave = useCallback(
    async (explicitValue?: T) => {
      if (readOnly) return;
      if (timerRef.current !== null) {
        window.clearTimeout(timerRef.current);
        timerRef.current = null;
      }

      const boundKey = fullKey;
      const boundSaveFn = boundSaveRef.current.key === boundKey ? boundSaveRef.current.fn : onSave;

      if (explicitValue !== undefined) {
        latestValueRef.current = explicitValue;
        latestDirtyRef.current = true;
        setValue(explicitValue);
        writeBackupFor(boundKey, explicitValue, true);
      }

      const targetValue = explicitValue !== undefined ? explicitValue : latestValueRef.current;
      const targetJson = JSON.stringify(targetValue);
      const lastSavedJson = lastSavedJsonByKeyRef.current.get(boundKey) ?? '';

      if (targetJson === lastSavedJson && !latestDirtyRef.current) {
        return;
      }

      if (activeKeyRef.current === boundKey) {
        setSaveState('saving');
        setSaveError(null);
      }

      await enqueueSingleFlight(boundKey, async () => {
        // If explicitValue was supplied, persist it; otherwise persist the latest value for this key
        const valueToPersist =
          explicitValue !== undefined
            ? explicitValue
            : activeKeyRef.current === boundKey
              ? latestValueRef.current
              : targetValue;
        const persistedJson = JSON.stringify(valueToPersist);

        try {
          await boundSaveFn(valueToPersist);
          lastSavedJsonByKeyRef.current.set(boundKey, persistedJson);
          if (activeKeyRef.current === boundKey) {
            if (JSON.stringify(latestValueRef.current) === persistedJson) {
              writeBackupFor(boundKey, valueToPersist, false);
              latestDirtyRef.current = false;
              setSaveState('saved');
              setHasRecoveredDraft(false);
            } else {
              setSaveState('dirty');
            }
          } else {
            // Key switched while in-flight: still clear backup for the completed key
            writeBackupFor(boundKey, valueToPersist, false);
          }
        } catch (err) {
          if (activeKeyRef.current === boundKey) {
            setSaveState('error');
            setSaveError(err instanceof Error ? err.message : String(err));
          }
          throw err;
        }
      });
    },
    [fullKey, onSave, readOnly, writeBackupFor],
  );

  const updateValue = useCallback(
    (updater: T | ((prev: T) => T), options?: { autoSave?: boolean }) => {
      if (readOnly) return;
      const boundKey = fullKey;
      const next =
        typeof updater === 'function'
          ? (updater as (prev: T) => T)(latestValueRef.current)
          : updater;
      latestValueRef.current = next;
      latestDirtyRef.current = true;
      setValue(next);
      writeBackupFor(boundKey, next, true);
      setSaveState('dirty');
      setSaveError(null);

      if (options?.autoSave !== false) {
        if (timerRef.current !== null) {
          window.clearTimeout(timerRef.current);
        }
        timerRef.current = window.setTimeout(() => {
          timerRef.current = null;
          if (activeKeyRef.current !== boundKey) return;
          void flushSave().catch(() => {
            // error state already recorded in hook
          });
        }, debounceMs);
      }
    },
    [debounceMs, flushSave, fullKey, readOnly, writeBackupFor],
  );

  // Best-effort flush on tab hide / pagehide so rapid exits never lose dirty edits
  useEffect(() => {
    if (readOnly) return;
    const handleFlushOnExit = () => {
      if (latestDirtyRef.current) {
        writeBackupFor(fullKey, latestValueRef.current, true);
        void flushSave().catch(() => {});
      }
    };
    const handleVisibility = () => {
      if (document.visibilityState === 'hidden') {
        handleFlushOnExit();
      }
    };
    window.addEventListener('pagehide', handleFlushOnExit);
    document.addEventListener('visibilitychange', handleVisibility);
    return () => {
      window.removeEventListener('pagehide', handleFlushOnExit);
      document.removeEventListener('visibilitychange', handleVisibility);
    };
  }, [flushSave, fullKey, readOnly, writeBackupFor]);

  const acceptRemote = useCallback(
    (fresh: T) => {
      if (timerRef.current !== null) {
        window.clearTimeout(timerRef.current);
        timerRef.current = null;
      }
      latestValueRef.current = fresh;
      latestDirtyRef.current = false;
      lastSavedJsonByKeyRef.current.set(fullKey, JSON.stringify(fresh));
      setValue(fresh);
      clearBackupFor(fullKey);
      setSaveState('saved');
      setHasRecoveredDraft(false);
      setSaveError(null);
    },
    [clearBackupFor, fullKey],
  );

  return {
    value,
    setValue: updateValue,
    acceptRemote,
    flushSave,
    saveState,
    saveError,
    hasRecoveredDraft,
    discardRecovered: () => acceptRemote(remoteValue),
  };
}
