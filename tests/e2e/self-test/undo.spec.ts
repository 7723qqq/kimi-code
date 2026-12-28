import { held, say } from '@moonshot-ai/testkit/model';

import { expect, selfTest } from '../support/scenario';

const SECOND_QUESTION = 'Ask the second question.';

selfTest('undo', {
  positive: {
    'withdraws the latest prompt with its reply and leaves the earlier turn': {
      run: async ({ product, model }) => {
        model.script(say('The first answer.'), say('The second answer.'), say('The second answer, once more.'));
        await product.send('Ask the first question.');
        await product.waitIdle();
        await product.send(SECOND_QUESTION);
        await product.waitIdle();
        await product.undo();
        await product.expectComposer(SECOND_QUESTION);
        await product.expectReply('The first answer.');
        await expect(product.expectTranscript(SECOND_QUESTION)).rejects.toThrow('did not find');
        await expect(product.expectTranscript('The second answer.')).rejects.toThrow('did not find');
        await product.submit(SECOND_QUESTION);
        await product.waitIdle();
        await product.expectReply('The second answer, once more.');
        const resent = model.requests('main')[2];
        expect(resent?.texts('user').filter((text) => text === SECOND_QUESTION)).toHaveLength(1);
        expect(resent?.texts('assistant')).not.toContain('The second answer.');
      },
    },
    'withdraws a prompt the user sent twice, and leaves the earlier one with its long answer': {
      run: async ({ product, model }) => {
        const long = Array.from({ length: 80 }, (_, index) => `Paragraph number ${index + 1}.`).join('\n\n');
        model.script(say(long), say('The short answer.'));
        await product.send('Ask the same question.');
        await product.waitIdle();
        await product.send('Ask the same question.');
        await product.waitIdle();
        await product.undo();
        await product.expectComposer('Ask the same question.');
        await product.expectReply('Paragraph number 80.');
        await expect(product.expectTranscript('The short answer.')).rejects.toThrow('did not find');
      },
    },
  },
  negative: {
    'fails when there is no message to withdraw': {
      run: async ({ product }) => {
        await expect(product.undo()).rejects.toThrow('no user message');
        await product.expectComposer('');
      },
    },
    'fails while a turn is running': {
      run: async ({ product, model }) => {
        model.script(held('busy', say('Finished after all.'), 1));
        await product.send('Take your time.');
        await model.hold('busy').reached();
        await expect(product.undo()).rejects.toThrow('needs an idle product');
        model.hold('busy').release();
        await product.waitIdle();
        await product.expectReply('Finished after all.');
      },
    },
  },
});
