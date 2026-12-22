/**
 * Runs `task` one at a time. A call made while it runs is not dropped: the
 * task runs once more when the current run ends (several such calls still
 * give a single extra run), so the last change always gets out.
 *
 * The cloud sync used to return early while a sync was in flight: the
 * playtime of a game closed during a favorite's sync stayed local until
 * something else triggered a sync.
 */
export function serialRun(task: () => Promise<void>) {
  let running = false;
  let again = false;
  const run = async (): Promise<void> => {
    if (running) {
      again = true;
      return;
    }
    running = true;
    try {
      do {
        again = false;
        await task();
      } while (again);
    } finally {
      running = false;
    }
  };
  return run;
}
