import { createApp } from 'vue';
import { createKimiI18n } from '@moonshot-ai/app-i18n';
import { IconResolverKey } from '@moonshot-ai/app-ui';
import { getIcon, type IconName } from '@moonshot-ai/app-ui/icons';
import '@moonshot-ai/app-ui/style.css';
import './pin.css';
import PinnedScreenshot from './PinnedScreenshot.vue';

const app = createApp(PinnedScreenshot);
const locale = new URLSearchParams(location.search).get('locale') === 'zh' ? 'zh' : 'en';
const i18n = createKimiI18n({ locale });
document.title = i18n.global.t('screenshot.pin.windowTitle');
app.use(i18n);
app.provide(IconResolverKey, (name) => getIcon(name as IconName)?.component);
app.mount('#app');
