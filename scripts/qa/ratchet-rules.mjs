// Shared by eslint.config.mjs (warn ceilings) and scripts/qa/ratchet.mjs
// (which findings count toward the eslint-limits ratchet).
export const eslintLimitRuleSettings = Object.freeze({
  complexity: ['warn', 203],
  'max-lines': ['warn', { max: 2550 }],
  'max-params': ['warn', 6],
});
export const eslintLimitRules = Object.keys(eslintLimitRuleSettings);
