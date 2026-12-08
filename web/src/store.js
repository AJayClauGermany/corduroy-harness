// The log, kept in the web page's storage, so that a reload opens the agent where it was.
//
// `commit` is called with each commit's events before anyone sees them, as a store on disk
// is; if it throws (storage full), the stream refuses every later commit, as it does when a
// disk is full.

export function storedEvents(storage, key = "corduroy.events") {
  const saved = storage.getItem(key);
  const events = saved ? JSON.parse(saved) : [];
  return {
    events,
    commit(batch) {
      events.push(...batch);
      storage.setItem(key, JSON.stringify(events));
    },
    clear() {
      events.length = 0;
      storage.removeItem(key);
    },
  };
}
