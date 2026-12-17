import * as undiciNpm from 'undici/index.js';

const { Agent, EnvHttpProxyAgent, fetch } = undiciNpm;

export { Agent, EnvHttpProxyAgent, fetch as undiciFetch };

export type Agent = InstanceType<typeof Agent>;

export type EnvHttpProxyAgent = InstanceType<typeof EnvHttpProxyAgent>;

export type Dispatcher = undiciNpm.Dispatcher;
