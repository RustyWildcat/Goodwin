import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {createRequire} from 'node:module';
import {resolve} from 'node:path';
import {pathToFileURL} from 'node:url';

// An optional package root lets this use the core bundled with an OpenPencil CLI installation.
const loader = createRequire(process.argv[2] ? resolve(process.argv[2], 'package.json') : import.meta.url);
const {parseFigFile} = await import(pathToFileURL(loader.resolve('@open-pencil/core/io/formats/fig')));
const file = process.argv[3] || new URL('./Goodwin Design System.fig', import.meta.url);
const bytes = await readFile(file);
const graph = await parseFigFile(bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength), {populate: 'all'});
const pages = graph.getPages();
const levels = ['01 · Атомы', '02 · Молекулы', '03 · Организмы', '04 · Шаблоны'];
const library = levels.map(name => {
  const page = pages.find(candidate => candidate.name === name);
  assert.ok(page, `Missing library page ${name}`);
  return page.id;
});
const levelOf = node => library.indexOf(graph.pageOf(node.id));
const children = node => graph.getChildren(node.id);
const descendants = node => graph.flattenTree(node.id).map(entry => entry.node);
const states = [];
const stateForCopy = new Map();
const pairedWidths = new Map([[1440, 720], [720, 1440], [390, 280], [280, 390]]);
const collection = [...graph.variableCollections.values()].find(c => c.name === 'Goodwin');
assert.ok(collection, 'Missing Goodwin variables');

function isTemplateInstance(instance) {
  if (instance?.type !== 'INSTANCE') return false;
  const master = graph.getMainComponent(instance.id);
  if (levelOf(master) === 3) return true;
  // Companion handoffs embed an actual shared state.
  return levelOf(master) < 0 && children(master).length === 1
    && isTemplateInstance(children(master)[0]);
}

for (const node of graph.nodes.values()) {
  if (node.type === 'INSTANCE') {
    assert.equal(graph.getMainComponent(node.id)?.type, 'COMPONENT', `Detached source of ${node.name}`);
  }
  for (const id of Object.values(node.boundVariables)) {
    assert.ok(graph.variables.has(id), `Missing variable on ${node.name}`);
  }
  for (const run of node.styleRuns) {
    const target = run.style.hyperlink;
    if (target?.type === 'NODE') assert.ok(graph.getNode(target.value), `Broken link on ${node.name}`);
    if (target?.type === 'URL') assert.ok(!target.value.startsWith('openpencil:'), `External design link on ${node.name}`);
  }
}

// A component may use its peers and smaller components. A screen template cannot become an atom's dependency.
for (const [level, id] of library.entries()) {
  const names = new Set();
  for (const item of graph.getChildren(id).filter(n => n.type === 'COMPONENT' || n.type === 'COMPONENT_SET')) {
    assert.ok(!names.has(item.name), `Duplicate master in ${levels[level]}: ${item.name}`);
    names.add(item.name);
  }
  for (const {node} of graph.flattenTree(id)) {
    if (node.type !== 'INSTANCE') continue;
    const master = graph.getMainComponent(node.id);
    const dependency = levelOf(master);
    assert.ok(dependency >= 0 && dependency <= level, `${levels[level]} contains an instance of ${master.name} from another level`);
  }
}

assert.ok(!pages.some(p => /^(Shared Mobile|Mobile Web) \/ /.test(p.name)), 'Group screens by task');
for (const template of graph.getChildren(library[3]).filter(n => n.type === 'COMPONENT')) {
  assert.match(template.name, /^(Десктоп|Моб) \/ /);
  assert.ok(!/Companion|веб/i.test(template.name), template.name);
}
for (const width of [390, 280]) {
  const shell = graph.getChildren(library[3]).find(n => n.name === `Моб / Панель / ${width} px` && n.type === 'COMPONENT');
  assert.ok(shell, `Missing shared mobile shell at ${width} px`);
  const owners = graph.getInstances(shell.id).map(n => graph.getNode(graph.pageOf(n.id))?.name ?? '');
  assert.ok(['Station / ', 'Профили / '].every(prefix => owners.some(name => name.startsWith(prefix))));
}

for (const page of pages.filter(p => p.name.includes(' / '))) {
  const frames = children(page).filter(n => n.type !== 'TEXT' && / · \d+ px$/.test(n.name));
  const names = new Set(frames.map(n => n.name));
  for (const state of frames) {
    assert.doesNotMatch(state.name, /(?:^| \/ )(?:Веб|Моб\. веб|Моб\. приложение|Mobile Web|Companion) · /i,
      `Name the user action instead of the host in ${page.name} / ${state.name}`);
    const width = Number(state.name.match(/(\d+) px$/)[1]);
    assert.equal(state.width, width, `${page.name} / ${state.name}`);
    const mate = pairedWidths.get(width);
    if (mate) assert.ok(names.has(state.name.replace(/\d+ px$/, mate + ' px')), `Missing paired width for ${state.name}`);
    if (state.type !== 'INSTANCE') assert.equal(children(state).length, 1, `Extra detached layers on ${page.name} / ${state.name}`);
    assert.ok(isTemplateInstance(state.type === 'INSTANCE' ? state : children(state)[0]), `Missing template on ${page.name} / ${state.name}`);
    if (width <= 390 && (page.name.startsWith('Home Server / ') || page.name === 'Station / Голосовой запрос')) {
      const expected = page.name.startsWith('Home Server / ') ? 'Навигация сервера · Дома' : 'Навигация · Колонка';
      const slot = descendants(state).find(n => n.name === 'Навигация' && children(n).some(
        child => child.type === 'INSTANCE' && graph.getMainComponent(child.id)?.name === `${expected} · ${width}`,
      ));
      assert.ok(slot, `Missing ${expected} in ${state.name}`);
      const [nav] = children(slot);
      assert.equal(slot.y + nav.y + nav.height, state.height, `Misplaced navigation in ${state.name}`);
    }
    states.push(state);
    for (const node of descendants(state)) {
      if (node.type === 'INSTANCE') stateForCopy.set(node.id, state.id);
    }
  }
}
assert.ok(states.length, 'No functional states found');
for (const name of ['Station / Вход в Goodwin', 'Station / Чат с колонкой', 'Plugins / Будильники', 'Plugins / Spotify', 'Home Server / Чат дома']) {
  const page = pages.find(p => p.name === name);
  assert.ok(page, `Missing scenario ${name}`);
  const widths = new Set(children(page).filter(n => states.includes(n)).map(n => n.width));
  assert.deepEqual([...widths].sort((a, b) => a - b), [280, 390, 720, 1440], name);
}

function content(instance) {
  return descendants(instance).filter(n => n.type === 'TEXT' && n.visible).map(n => n.text);
}

const installer = pages.find(page => page.name === 'Установщик / Станция');
assert.ok(installer, 'Missing the native installer');
for (const width of [460, 580]) {
  const screens = children(installer).filter(screen => screen.width === width);
  assert.equal(screens.length, 9, `Installer at ${width}px`);
  const finish = screens.find(screen => screen.name.startsWith('Goodwin установлен · сеть'));
  const labels = content(finish);
  for (const label of ['http://192.168.1.42:8787/', 'Настроить Goodwin', 'Копировать адрес', 'Назад']) {
    assert.ok(labels.includes(label), `Missing ${label} in ${finish.name}`);
  }
}

const packages = pages.find(page => page.name === 'Plugins / Плагины');
for (const width of [280, 390, 720, 1440]) {
  const updated = children(packages).find(node => node.name === `Обновления проверены · ${width} px`);
  for (const label of ['Проверить обновления', 'Обновить до 0.2.0', 'Более новой версии нет']) {
    assert.ok(content(updated).includes(label), `Missing ${label} in ${updated.name}`);
  }
  for (const kind of ['Каталог', 'Репозиторий добавлен']) {
    const state = children(packages).find(node => node.name === `${kind} · ${width} px`);
    const labels = content(state);
    for (const label of ['Плагины сообщества', 'Добавить репозиторий', 'Официальные плагины', 'Установить']) {
      assert.ok(labels.includes(label), `Missing ${label} in ${state.name}`);
    }
    if (kind === 'Репозиторий добавлен') assert.ok(labels.includes('lights'), state.name);
  }
}
for (const width of [280, 390]) {
  for (const kind of ['Установлены', 'Отключён', 'Обновляется']) {
    const state = children(packages).find(node => node.name === `${kind} · ${width} px`);
    const labels = content(state);
    assert.ok(labels.includes('Загрузить пакет') && labels.includes(kind === 'Отключён' ? 'Wake-word dataset' : 'Таймеры'), state.name);
    assert.ok(descendants(state).some(node => node.type === 'INSTANCE'
      && graph.getMainComponent(node.id)?.name === 'ellipsis'), `Missing package actions in ${state.name}`);
    if (kind === 'Отключён') assert.ok(labels.includes('Включить плагин') && labels.includes('Удалить'), state.name);
  }
}

const homeTimers = pages.find(page => page.name === 'Home Server / Таймеры');
for (const state of children(homeTimers).filter(n => n.width <= 390 && states.includes(n))) {
  const labels = content(state);
  assert.ok(labels.includes('Имя (необязательно)'), `Missing timer name in ${state.name}`);
  if (!state.name.includes('клавиатура')) {
    for (const label of ['Исходная колонка', 'Где подать сигнал', 'Минуты', 'Секунды']) {
      assert.ok(labels.includes(label), `Missing ${label} in ${state.name}`);
    }
  }
}

const stationChat = pages.find(page => page.name === 'Station / Чат с колонкой');
const timers = pages.find(page => page.name === 'Plugins / Таймеры');
for (const state of children(timers).filter(node => node.width <= 390 && /(?:Нет таймеров|Идёт отсчёт|Завершён) ·/.test(node.name))) {
  const labels = content(state);
  for (const label of ['Минуты', 'Секунды', 'Имя (необязательно)', 'Поставить таймер']) {
    assert.ok(labels.includes(label), `Missing ${label} in ${state.name}`);
  }
}
for (const width of [280, 390, 720, 1440]) {
  const state = children(stationChat).find(node => node.name === `Новый ответ ниже · ${width} px`);
  assert.ok(state && content(state).includes('К последним сообщениям'), `Missing chat jump action at ${width}px`);
}

const dashboard = pages.find(page => page.name === 'Station / Сейчас');
const messageRow = node => descendants(node).find(candidate => candidate.type === 'INSTANCE'
  && graph.getMainComponent(candidate.id)?.name.startsWith('Строка сообщения / '));
function verifyMessageRow(screen) {
  const row = messageRow(screen);
  assert.ok(row, `Missing compact message row in ${screen.name}`);
  const draft = children(row).find(node => node.name === 'Текст сообщения');
  const send = children(row).find(node => node.name === 'Отправить');
  assert.ok(draft && send?.type === 'INSTANCE', `Missing draft or send control in ${screen.name}`);
  assert.equal(send.x + send.width + 4, row.width, screen.name);
  assert.equal(send.y + send.height + 4, row.height, screen.name);
  assert.ok(send.width >= 44 && draft.x + draft.width <= send.x, screen.name);
  if (graph.getMainComponent(row.id)?.name === 'Строка сообщения / Пустая') {
    assert.ok(content(draft).includes('Сообщение'), `Missing message placeholder in ${screen.name}`);
  }
}
for (const state of children(stationChat).filter(node => states.includes(node) && !node.name.startsWith('Подтверждение очистки'))) {
  verifyMessageRow(state);
}
for (const state of children(dashboard).filter(node => states.includes(node))) {
  verifyMessageRow(state);
  if (state.width > 390) continue;
  const card = descendants(state).find(node => node.type === 'INSTANCE'
    && graph.getMainComponent(node.id)?.name.startsWith('Мини-чат колонки · '));
  assert.ok(card, `Missing mobile chat card in ${state.name}`);
  const title = children(card).find(node => node.name === 'Чат с колонкой');
  const options = children(card).find(node => graph.getMainComponent(node.id)?.name === 'Кнопка настроек чата');
  assert.ok(title && content(title).includes('Чат с колонкой') && options, `Missing chat heading or settings in ${state.name}`);
  assert.ok(title.x + title.width <= options.x, `Chat header overlaps in ${state.name}`);
  assert.equal(title.y + title.height / 2, options.y + options.height / 2, state.name);
}
const spotify = pages.find(page => page.name === 'Plugins / Spotify');
for (const width of [280, 390, 720, 1440]) {
  const buffering = children(spotify).find(node => node.width === width && node.name.includes('Буферизация') && states.includes(node));
  assert.ok(buffering && content(buffering).includes('Пауза'), `Buffering must retain the pause control at ${width}px`);
}
for (const state of children(dashboard).filter(node => / · \d+ px$/.test(node.name))) {
  const expected = state.width < 600 ? state.name.includes('Активные карточки') : !state.name.startsWith('Нет карточек');
  if (!expected) continue;
  const instances = descendants(state).filter(node => node.type === 'INSTANCE');
  const sources = instances.map(node => graph.getMainComponent(node.id)?.name);
  const action = state.width < 600 ? 'Пауза' : 'Продолжить';
  for (const master of ['Обложка / Пластинка', `Кнопка плеера / ${action}`, `Управление плеером / ${action}`]) {
    assert.ok(sources.includes(master), `Missing ${master} in ${state.name}`);
  }
  for (const command of ['Предыдущий трек', action, 'Следующий трек']) {
    const control = instances.find(node => graph.getMainComponent(node.id)?.name === `Кнопка плеера / ${command}`);
    assert.ok(control?.width === 48 && control.height === 48, `Missing 48px player control ${command} in ${state.name}`);
  }
}
for (const width of [280, 390, 720, 1440]) {
  const variants = children(dashboard).filter(node => states.includes(node) && node.width === width);
  const ready = variants.find(node => /Активные карточки|На связи/.test(node.name));
  const loading = variants.find(node => node.name.includes('Загрузка карточки'));
  const refresh = (state, label) => descendants(state).find(node => node.type === 'INSTANCE'
    && graph.getMainComponent(node.id)?.name === label);
  const button = refresh(ready, 'Обновить прогноз');
  const spinner = refresh(loading, 'Обновить прогноз / Загрузка');
  assert.ok(button?.width === 48 && button.height === 48, `Missing forecast refresh at ${width}px`);
  assert.ok(spinner, `Missing forecast refresh progress at ${width}px`);
  assert.deepEqual([spinner.x, spinner.y, spinner.width, spinner.height], [button.x, button.y, button.width, button.height]);
  assert.ok(content(ready).includes('Open-Meteo'), `Missing forecast attribution at ${width}px`);
  if (width <= 390) {
    const weatherCard = control => graph.getNode(graph.getNode(control.parentId).parentId);
    assert.equal(weatherCard(button).height, weatherCard(spinner).height, `Forecast card changes size at ${width}px`);
  }
}
for (const state of children(dashboard).filter(node => /(?:720|1440) px$/.test(node.name))) {
  const miniChat = descendants(state).find(node => node.type === 'INSTANCE'
    && node.height === 448 && graph.getMainComponent(node.id)?.name === 'Карточка раздела'
    && content(node).includes('Разговор с колонкой'));
  assert.ok(miniChat, `Missing fixed-height dashboard conversation in ${state.name}`);
  const labels = content(miniChat);
  for (const action of ['Открыть чат', 'Управление колонкой']) {
    assert.ok(labels.includes(action), `Missing ${action} in ${state.name}`);
  }
}

// Exercise the editor's native synchronization in memory. Keep each state's content and local dimensions.
for (const [level, pageId] of library.entries()) {
  const masters = graph.flattenTree(pageId).map(e => e.node).filter(n => n.type === 'COMPONENT');
  const copiesOf = master => graph.getInstances(master.id).filter(n => stateForCopy.has(n.id) && !n.instanceOverrides.self.has('opacity'));
  const examples = ['Kind=Primary, State=Default', 'Поле с подписью'];
  const master = level < examples.length ? masters.find(n => n.name === examples[level])
    : masters.reduce((most, next) => copiesOf(most).length >= copiesOf(next).length ? most : next);
  assert.ok(master, `Missing master in ${levels[level]}`);
  const copies = copiesOf(master);
  assert.ok(copies.length, `No screen uses ${master.name}`);
  const original = copies.map(n => [n.width, n.height, content(n)]);
  const opacity = master.opacity === 0.73 ? 0.81 : 0.73;
  const controlSlot = level === 1 && children(master).find(n => n.name === 'Контрол');
  if (level === 1) {
    assert.ok(controlSlot, 'The labelled field must expose its control slot');
    graph.updateNode(controlSlot.id, {y: controlSlot.y + 4});
  }
  graph.updateNode(master.id, {opacity});
  graph.syncInstances(master.id);
  for (const [i, copy] of copies.entries()) {
    assert.equal(copy.opacity, opacity, `Stale instance of ${master.name}`);
    assert.deepEqual([copy.width, copy.height, content(copy)], original[i], `Lost local content or size on ${copy.name}`);
    if (controlSlot) assert.equal(children(copy).find(n => n.name === 'Контрол')?.y, controlSlot.y, `Stale control spacing on ${copy.name}`);
  }
  const affected = new Set(copies.map(n => stateForCopy.get(n.id))).size;
  console.log(`${levels[level]} · ${master.name} · ${affected} frames`);
}
console.log(`Verified ${states.length} functional frames in ${pages.length} pages.`);
