// Exercise loading: the file picker, drag-and-drop, saved imports and bundled
// fetches share one generation and one display callback, so only the newest
// load may deliver its result. Kept free of bridge.js state so loading stays
// independent of the Web MIDI device layer.

export function createExerciseLoad({ withDataStore }) {
  let generation = 0;
  let dropController;
  let midiFileCallback;

  async function loadSavedImport(hash) {
    const current = ++generation;
    try {
      const item = await withDataStore('imports', 'readonly', store => store.get(hash));
      if (current !== generation) return;
      if (!item) throw new Error('This MIDI file is no longer in the local library.');
      if (!midiFileCallback) throw new Error('MIDI import is not ready yet.');
      midiFileCallback(new Uint8Array(item.bytes), item.name, '', undefined, '');
    } catch (error) {
      if (current === generation) throw error;
    }
  }

  async function readFile(file, callback, maxFileBytes) {
    if (!file) return;
    const current = ++generation;
    if (file.size > maxFileBytes) {
      callback(new Uint8Array(), file.name, `Files larger than ${maxFileBytes / 1024 / 1024} MB are not supported.`, undefined, '');
      return;
    }
    try {
      const bytes = await file.arrayBuffer();
      if (current === generation) callback(new Uint8Array(bytes), file.name, '', undefined, '');
    } catch (error) {
      if (current === generation) callback(new Uint8Array(), file.name, error?.message || 'Could not read file.', undefined, '');
    }
  }

  function chooseMidi(callback, maxFileBytes) {
    midiFileCallback = callback;
    const input = document.createElement('input');
    input.type = 'file';
    input.accept = '.mid,.midi,audio/midi';
    input.onchange = () => readFile(input.files?.[0], callback, maxFileBytes);
    input.click();
  }

  async function loadBundled(url, callback, saveToLibrary = false, displayName = '', builtinId = '') {
    const current = ++generation;
    try {
      const response = await fetch(url);
      if (!response.ok) throw new Error(`HTTP ${response.status}`);
      const bytes = await response.arrayBuffer();
      if (current === generation) callback(new Uint8Array(bytes), displayName || url.split('/').pop(), '', saveToLibrary, builtinId || '');
    } catch (error) {
      if (current === generation) callback(new Uint8Array(), displayName || url, error?.message || 'Could not load bundled exercise.');
    }
  }

  async function loadBundledFromLibrary(url, displayName = '', builtinId = '') {
    if (!midiFileCallback) return;
    return loadBundled(url, midiFileCallback, false, displayName, builtinId);
  }

  // Standalone byte fetch: no display callback and no generation, so a caller
  // that only needs the bytes is never superseded by a competing display load.
  async function fetchBundledMidi(url) {
    const response = await fetch(url);
    if (!response.ok) throw new Error(`HTTP ${response.status}`);
    return new Uint8Array(await response.arrayBuffer());
  }

  function cancelExerciseLoad() {
    generation++;
  }

  function bindDrop(callback, maxFileBytes) {
    midiFileCallback = callback;
    dropController?.abort();
    dropController = new AbortController();
    const element = document.getElementById('score-card');
    if (!element) return;
    const options = { signal: dropController.signal };
    const over = event => { event.preventDefault(); element.classList.add('dragging'); };
    element.addEventListener('dragover', over, options);
    element.addEventListener('dragleave', () => element.classList.remove('dragging'), options);
    element.addEventListener('drop', event => { event.preventDefault(); element.classList.remove('dragging'); readFile(event.dataTransfer?.files?.[0], callback, maxFileBytes); }, options);
  }

  return {
    loadSavedImport,
    chooseMidi,
    loadBundled,
    loadBundledFromLibrary,
    fetchBundledMidi,
    cancelExerciseLoad,
    bindDrop,
  };
}
