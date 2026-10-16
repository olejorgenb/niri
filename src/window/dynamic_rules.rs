//! Dynamic window rules: named window rules set and unset over IPC.
//!
//! They resolve between the config rules: config rules without `match` or `exclude` first, then
//! the dynamic rules in the order they were set, then the remaining config rules. Later rules
//! win, so a dynamic rule overrides global config rules, and specific config rules override it.

use niri_config::window_rule::WindowRule;

use crate::niri::Niri;

#[derive(Debug, Clone, PartialEq)]
pub struct DynamicRule {
    pub name: String,
    pub rule: WindowRule,
    /// Remove the rule when the first window it matches is mapped.
    pub oneshot: bool,
}

#[derive(Debug)]
pub struct DynamicWindowRules {
    rules: Vec<DynamicRule>,
    /// Config and dynamic rules, in the order to resolve them in.
    effective: Vec<WindowRule>,
}

impl DynamicWindowRules {
    pub fn new(config: &[WindowRule]) -> Self {
        Self {
            rules: Vec::new(),
            effective: config.to_vec(),
        }
    }

    /// The window rules to resolve windows against, in place of the config's.
    pub fn effective(&self) -> &[WindowRule] {
        &self.effective
    }

    pub fn rules(&self) -> &[DynamicRule] {
        &self.rules
    }

    fn rebuild(&mut self, config: &[WindowRule]) {
        self.effective = build_effective_rules(config, &self.rules);
    }
}

fn is_specific(rule: &WindowRule) -> bool {
    !rule.matches.is_empty() || !rule.excludes.is_empty()
}

fn build_effective_rules(config: &[WindowRule], dynamic: &[DynamicRule]) -> Vec<WindowRule> {
    if dynamic.is_empty() {
        return config.to_vec();
    }

    let global = config.iter().filter(|r| !is_specific(r));
    let dynamic = dynamic.iter().map(|d| &d.rule);
    let specific = config.iter().filter(|r| is_specific(r));
    global.chain(dynamic).chain(specific).cloned().collect()
}

impl Niri {
    /// Sets a dynamic window rule, replacing the one with the same name.
    ///
    /// The rule moves to the end, so it wins over the other dynamic rules.
    pub fn set_dynamic_window_rule(&mut self, name: String, rule: WindowRule, oneshot: bool) {
        let rules = &mut self.dynamic_window_rules.rules;
        rules.retain(|r| r.name != name);
        rules.push(DynamicRule {
            name,
            rule,
            oneshot,
        });

        self.rebuild_effective_window_rules();
        self.recompute_window_rules();
    }

    /// Removes a dynamic window rule. Does nothing if no rule has this name.
    pub fn unset_dynamic_window_rule(&mut self, name: &str) {
        let rules = &mut self.dynamic_window_rules.rules;
        let len = rules.len();
        rules.retain(|r| r.name != name);
        if rules.len() == len {
            return;
        }

        self.rebuild_effective_window_rules();
        self.recompute_window_rules();
    }

    /// Rebuilds the effective window rules from the config and the dynamic rules.
    ///
    /// Must be called when the config's window rules change.
    pub fn rebuild_effective_window_rules(&mut self) {
        let config = self.config.borrow();
        self.dynamic_window_rules.rebuild(&config.window_rules);
    }
}

#[cfg(test)]
mod tests {
    use niri_config::window_rule::Match;

    use super::*;

    fn rule(opacity: f32) -> WindowRule {
        WindowRule {
            opacity: Some(opacity),
            ..Default::default()
        }
    }

    fn with_match(mut rule: WindowRule) -> WindowRule {
        rule.matches.push(Match::default());
        rule
    }

    fn with_exclude(mut rule: WindowRule) -> WindowRule {
        rule.excludes.push(Match::default());
        rule
    }

    fn dynamic(name: &str, rule: WindowRule) -> DynamicRule {
        DynamicRule {
            name: name.to_owned(),
            rule,
            oneshot: false,
        }
    }

    fn opacities(rules: &[WindowRule]) -> Vec<f32> {
        rules.iter().map(|r| r.opacity.unwrap()).collect()
    }

    #[test]
    fn no_dynamic_rules_keeps_config_list() {
        let config = vec![
            with_match(rule(1.)),
            rule(2.),
            with_exclude(rule(3.)),
            rule(4.),
        ];
        let effective = build_effective_rules(&config, &[]);
        assert_eq!(effective, config);
    }

    #[test]
    fn dynamic_rules_go_between_global_and_specific() {
        let config = vec![
            with_match(rule(1.)),
            rule(2.),
            with_exclude(rule(3.)),
            rule(4.),
        ];
        let dynamic = [dynamic("a", rule(10.)), dynamic("b", with_match(rule(11.)))];
        let effective = build_effective_rules(&config, &dynamic);
        assert_eq!(opacities(&effective), [2., 4., 10., 11., 1., 3.]);
    }
}
