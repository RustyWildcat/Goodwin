import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { test } from 'node:test';
import { chromium } from 'playwright-core';

const dist = new URL('../build/tauri-ui/', import.meta.url);
const origin = 'http://companion.test';
const id = '0123456789abcdef0123456789abcdef';
const stableAddress = `http://goodwin-${id}.local:8787/`;

test('the phone opens bundled speaker and server screens and isolates custom plugin pages', async t => {
  const browser = await chromium.launch({
    ...(process.env.CHROME_PATH ? { executablePath: process.env.CHROME_PATH } : { channel: 'msedge' }),
  });
  t.after(() => browser.close());
  const page = await browser.newPage({ viewport: { width: 360, height: 740 }, isMobile: true });
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  const loadFailures = [];
  page.on('console', message => { if (message.type() === 'error') loadFailures.push(message.text().slice(0, 300)); });
  page.on('requestfailed', request => loadFailures.push(`${request.failure().errorText} ${request.url()}`));
  const server = 'https://goodwin.example:8790/';
  const speaker = 'http://192.0.2.15:8788/';
  const serverPanel = 'http://server-panel.test';
  const speakerPanel = 'http://speaker-panel.test';
  const panelRequests = [];
  const discoveryRequests = [];
  await page.exposeFunction('recordDiscovery', speakerId => { discoveryRequests.push(speakerId); });
  const fixture = {
    id: 'fixture', title: { ru: 'Тестовый плагин', en: 'Fixture plugin' }, status: 'ready',
    revision: 'v1', web: { entry: 'ui/index.mjs' },
    pages: [{ id: 'fixture', path: '', title: { ru: 'Тестовый плагин', en: 'Fixture plugin' } }],
    providers: [],
  };
  const ticket = '00000000-0000-4000-8000-000000000001';
  const frame = '/companion/plugin-frame/' + ticket;
  const navigation = await readFile(new URL('../src-tauri/src/return-to-profiles.js', import.meta.url), 'utf8');
  async function asset(route, path, headers) {
    const types = { js: 'application/javascript', html: 'text/html', css: 'text/css' };
    await route.fulfill({ contentType: types[path.split('.').pop()], body: await readFile(new URL(path, dist)), headers });
  }
  await page.route(origin + '/**', async route => {
    const file = new URL(route.request().url()).pathname.slice(1) || 'index.html';
    await asset(route, file);
  });
  for (const [panel, device, role] of [[serverPanel, server, 'server'], [speakerPanel, speaker, 'station']]) {
    await page.route(panel + '/**', async route => {
      const { pathname } = new URL(route.request().url());
      const cors = { 'access-control-allow-origin': '*' };
      if (pathname.startsWith('/assets/') || pathname === '/plugin-runtime-v1.js') return asset(route, pathname.slice(1), cors);
      if (pathname === frame + '/index.html') return asset(route, 'companion-plugin.html', {
        'content-security-policy': `sandbox allow-scripts; default-src 'none'; script-src ${panel}; style-src ${panel} 'unsafe-inline'; font-src data:`,
      });
      if (pathname === frame + '/assets/ui/index.mjs') {
        return route.fulfill({ contentType: 'application/javascript', headers: cors, body: `
          import { createSignal } from "/plugin-runtime-v1.js";
          export function mount(container, context) {
            if (typeof createSignal !== "function") throw Error("Missing plugin runtime");
            void context.request("fixture-data").then(({ message }) => {
              container.textContent = message;
            });
          }
        ` });
      }
      if (pathname.startsWith('/api/')) panelRequests.push({ role, pathname });
      const json = {
        '/companion/target': { origin: new URL(device).origin, profiles: [] },
        '/api/capabilities': { role, device: 'bergamot', panel_updates: 'poll', manage_homes: true, wake_runtimes: [] },
        '/api/access': { authorized: true, protected: false, setup_required: false },
        '/api/state': {
          settings: { listening: true, assistant: { engine: 'cascade', pipeline: {
            chat: { provider: '' }, transcription: { provider: '' }, speech: { provider: '' },
          } } }, plugins: [fixture], messages: [], system_events: [], model: true, microphone: true,
        },
        '/api/homes': [],
        '/companion/plugin-frame': { url: frame + '/index.html' },
        '/api/plugins/fixture/fixture-data': { message: 'Данные плагина через API' },
      }[pathname];
      if (json !== undefined) return route.fulfill({ json });
      if (pathname.startsWith('/api/') || pathname.startsWith('/companion/')) return route.fulfill({ status: 404, json: { error: 'not_found' } });
      return asset(route, 'companion-panel.html');
    });
  }

  await page.addInitScript(({ id, stableAddress, server, serverPanel, speaker, speakerPanel }) => {
    if (window !== window.top) return;
    localStorage.setItem('goodwin-language', 'ru');
    if (location.origin !== 'http://companion.test') return;
    window.openedPanels = [];
    window.discoveredSpeakers = [{ id, name: 'Кухня', addresses: ['192.0.2.15'], panelUrl: stableAddress }];
    window.__TAURI__ = { core: { async invoke(command, args) {
      switch (command) {
        case 'plugin:device|legacy_profiles':
          if (sessionStorage.getItem('restored')) throw Error('repeated import');
          sessionStorage.setItem('restored', '1');
          return { profiles: JSON.stringify({ activeId: 'home', profiles: [
            { id: 'home', name: 'Дом', address: 'wss://goodwin.example:8790', mode: 'server' },
          ] }) };
        case 'plugin:device|discover':
          await window.recordDiscovery(args?.speakerId ?? null);
          return { speakers: window.discoveredSpeakers };
        case 'open_external':
          window.openedPanels.push(args);
          return;
        case 'open_panel':
          if (args.url === server) return serverPanel;
          if (args.url === speaker) return speakerPanel;
          throw Error('Unexpected device address');
        default: throw Error(command);
      }
    } } };
  }, { id, stableAddress, server, serverPanel, speaker, speakerPanel });
  await page.goto(origin);
  const manageServer = page.getByRole('link', { name: 'Управлять сервером' });
  const openInBrowser = page.getByRole('link', { name: 'Открыть в браузере' });
  await openInBrowser.click();
  assert.deepEqual(await page.evaluate(() => window.openedPanels), [{ url: server }]);
  await manageServer.click();
  await page.waitForURL(serverPanel + '/');
  await page.getByText('Дома', { exact: true }).first().waitFor();
  await page.goBack();
  await page.getByRole('button', { name: 'Добавить профиль' }).click();
  await page.getByRole('button', { name: 'Найти колонки в сети' }).click();
  await page.getByRole('button', { name: /Кухня ·/ }).click();
  await page.getByRole('button', { name: 'Сохранить' }).click();
  const profileMenu = page.getByLabel('Действия профиля · Кухня', { exact: true });
  const editProfile = page.getByRole('button', { name: 'Редактировать профиль', exact: true });
  const deleteProfile = page.getByRole('button', { name: 'Удалить', exact: true });
  for (const width of [280, 360]) {
    await page.setViewportSize({ width, height: 740 });
    await profileMenu.click();
    for (const action of [editProfile, deleteProfile]) {
      assert.equal(await action.evaluate(button => {
        const label = document.createRange();
        label.selectNodeContents(button);
        return new Set(Array.from(label.getClientRects(), rect => rect.top)).size;
      }), 1, `Profile action should fit on one line at ${width}px`);
      const bounds = await action.boundingBox();
      assert.ok(bounds && bounds.x >= 0 && bounds.x + bounds.width <= width);
    }
    await profileMenu.click();
  }
  await profileMenu.click();
  await editProfile.click();
  await page.getByRole('dialog', { name: 'Редактировать профиль' }).waitFor();
  await page.getByRole('button', { name: 'Отмена', exact: true }).click();
  await profileMenu.click();
  await deleteProfile.click();
  const deleteDialog = page.getByRole('dialog', { name: 'Удалить профиль?' });
  await deleteDialog.getByRole('button', { name: 'Отмена', exact: true }).click();
  await page.getByRole('button', { name: /Кухня.*Колонка/ }).click();
  await page.reload();
  await page.evaluate(() => { window.discoveredSpeakers[0].addresses = ['fe80::1']; });
  await openInBrowser.click();
  await page.getByRole('alert').filter({ hasText: 'Колонка не найдена.' }).waitFor({ timeout: 5000 });
  assert.deepEqual(await page.evaluate(() => window.openedPanels), []);
  await page.evaluate(() => {
    const discovered = window.discoveredSpeakers[0];
    discovered.addresses = ['fd00::1', '192.0.2.15'];
    discovered.panelUrl = discovered.panelUrl.replace(':8787', ':8788');
  });
  await openInBrowser.click();
  await page.waitForFunction(() => window.openedPanels.length === 1);
  assert.deepEqual(await page.evaluate(() => window.openedPanels), [{ url: speaker }]);
  assert.equal(await page.evaluate(() => JSON.parse(localStorage.getItem('goodwin.profiles.v1')).profiles.find(p => p.mode === 'speaker').address), stableAddress);
  await page.getByRole('link', { name: 'Управлять колонкой' }).click();
  await page.waitForURL(speakerPanel + '/');
  assert.deepEqual(discoveryRequests, [null, id, id, id]);
  const composer = page.getByRole('textbox', { name: 'Сообщение' });
  await composer.waitFor();
  const heading = page.getByRole('heading', { name: 'Чат с колонкой' });
  await heading.waitFor();
  assert.ok(panelRequests.some(({ role, pathname }) => role === 'station' && pathname === '/api/state'));
  await page.goto(speakerPanel + '/plugins/fixture');
  await page.locator('iframe[sandbox="allow-scripts"]').waitFor();
  await page.frameLocator('iframe').getByText('Данные плагина через API').waitFor({ timeout: 8000 }).catch(error => {
    throw new Error(JSON.stringify({ errors, loadFailures, panelRequests, frames: page.frames().map(item => item.url()) }), { cause: error });
  });
  assert.ok(panelRequests.some(({ pathname }) => pathname === '/api/plugins/fixture/fixture-data'));
  await page.evaluate(`(${navigation})(${JSON.stringify(origin)})`);
  await page.locator('a[href="/profiles"]:visible').first().click();
  await page.waitForURL(origin + '/');
  await page.getByRole('link', { name: 'Управлять колонкой' }).waitFor();
  assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
  assert.deepEqual(errors, []);
});
