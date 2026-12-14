import {
  MAX_IMAGE_EDGE_PX,
  READ_IMAGE_BYTE_BUDGET,
  type IImageLimitsService,
} from '@moonshot-ai/agent-core-v2';

export const stubAcpImageLimits: IImageLimitsService = {
  _serviceBrand: undefined,
  maxEdgePx: () => MAX_IMAGE_EDGE_PX,
  readByteBudget: () => READ_IMAGE_BYTE_BUDGET,
};
