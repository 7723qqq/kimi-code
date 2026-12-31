const assert = require('node:assert/strict');
const vm = require('node:vm');
const bootstrap = __BOOTSTRAP__;
const messages = [];
const handlers = new Map();
const realm = {
  window: null,
  nativeDeliver: (message) => messages.push(JSON.parse(message)),
  register: (name, listener) => handlers.set(name, listener),
};
realm.window = realm;
realm.top = realm;
vm.createContext(realm);
vm.runInContext(`
  globalThis.ipc = { postMessage: function(message) { nativeDeliver(message); } };
  globalThis.addEventListener = function(name, listener) { register(name, listener); };
`, realm);
vm.runInContext(bootstrap, realm);
vm.runInContext(`
  globalThis.leaks = [];
  globalThis.replacedSends = [];
  globalThis.__kimiBrowserControlMode = 'running';
  JSON.stringify = function(value) { leaks.push(value); throw Error('page stringify'); };
  Object.prototype.toJSON = function() { leaks.push(this); throw Error('page toJSON'); };
  Object.prototype.pointerKind = { toJSON() { leaks.push(this); return 'down'; } };
  Object.prototype.inputType = { toJSON() { leaks.push(this); return 'keyDown'; } };
  ipc.postMessage = function(value) { replacedSends.push(value); };
  Date.now = function() { throw Error('page Date.now'); };
  Function.prototype.bind = function() { throw Error('page bind'); };
`, realm);
const event = (trusted) => ({
  isTrusted: trusted, clientX: 10, clientY: 20, buttons: 1,
  preventDefault() { this.defaultPrevented = true; },
  stopPropagation() { this.propagationStopped = true; },
});
for (const name of ['mousemove', 'mousedown', 'mouseup', 'wheel', 'keydown', 'input', 'resize']) {
  handlers.get(name)(event(false));
}
assert.equal(messages.length, 0, 'synthetic page input reached the native channel');
for (const name of ['mousemove', 'mousedown', 'mouseup', 'wheel', 'keydown', 'input', 'resize']) {
  handlers.get(name)(event(true));
}
assert.equal(realm.leaks.length, 0, 'input token reached a page-replaceable serializer or prototype');
assert.equal(realm.replacedSends.length, 0, 'input token reached the replaced IPC sender');
assert.equal(messages.length, 10);
assert.ok(messages.every((message) => message.tabId === 'adversarial-input-tab' && /^[a-f0-9]{64}$/.test(message.inputToken)));
assert.deepEqual(messages.filter((message) => message.type === 'input').map((message) => message.inputType), ['mouseDown', 'mouseWheel', 'keyDown']);
assert.ok(messages.some((message) => message.type === 'resize'));
vm.runInContext(`globalThis.__kimiBrowserControlMode = '';`, realm);
const before = messages.length;
handlers.get('mousedown')(event(false));
assert.equal(messages.length, before);
console.log('native-input-adversarial: trusted inputs delivered; forged events, serializers, prototypes and IPC replacements rejected');
