//! Port of packages/app-core/src/lib/riveInputs.ts.

#[derive(Clone, Debug, PartialEq)]
pub enum RiveInputValue {
    Bool(bool),
    Number(f64),
}

#[derive(Clone, Debug, PartialEq)]
pub struct RiveInputState {
    pub name: String,
    pub value: Option<RiveInputValue>,
    pub fire_count: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RiveStateMachine {
    pub name: String,
    pub inputs: Vec<RiveInputState>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RiveLike {
    pub state_machines: Vec<RiveStateMachine>,
}

impl RiveLike {
    pub fn state_machine_names(&self) -> Vec<String> {
        self.state_machines.iter().map(|sm| sm.name.clone()).collect()
    }

    pub fn state_machine_inputs(&self, state_machine: &str) -> Option<&[RiveInputState]> {
        self.state_machines
            .iter()
            .find(|sm| sm.name == state_machine)
            .map(|sm| sm.inputs.as_slice())
    }
}

pub fn find_input(rive: &RiveLike, name: &str) -> Option<(usize, usize)> {
    for (sm_index, state_machine) in rive.state_machines.iter().enumerate() {
        if let Some(input_index) = state_machine.inputs.iter().position(|input| input.name == name) {
            return Some((sm_index, input_index));
        }
    }
    None
}

pub fn fire_trigger(rive: &mut RiveLike, name: &str) -> bool {
    let Some((sm_index, input_index)) = find_input(rive, name) else {
        return false;
    };
    let input = &mut rive.state_machines[sm_index].inputs[input_index];
    input.fire_count += 1;
    true
}

pub fn set_input_value(rive: &mut RiveLike, name: &str, value: RiveInputValue) -> bool {
    let Some((sm_index, input_index)) = find_input(rive, name) else {
        return false;
    };
    let input = &mut rive.state_machines[sm_index].inputs[input_index];
    let matches_type = matches!(
        (&input.value, &value),
        (Some(RiveInputValue::Bool(_)), RiveInputValue::Bool(_))
            | (Some(RiveInputValue::Number(_)), RiveInputValue::Number(_))
    );
    if !matches_type {
        return false;
    }
    input.value = Some(value);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rive() -> RiveLike {
        RiveLike {
            state_machines: vec![
                RiveStateMachine { name: "empty".to_string(), inputs: vec![] },
                RiveStateMachine {
                    name: "idle".to_string(),
                    inputs: vec![
                        RiveInputState {
                            name: "hover".to_string(),
                            value: Some(RiveInputValue::Bool(false)),
                            fire_count: 0,
                        },
                        RiveInputState {
                            name: "click".to_string(),
                            value: None,
                            fire_count: 0,
                        },
                    ],
                },
            ],
        }
    }

    #[core::prelude::v1::test]
    fn finds_inputs_across_state_machines() {
        let mut r = rive();
        assert_eq!(find_input(&r, "hover"), Some((1, 0)));
        assert!(find_input(&r, "missing").is_none());
        assert!(fire_trigger(&mut r, "click"));
        assert!(!fire_trigger(&mut r, "missing"));
        assert_eq!(r.state_machines[1].inputs[1].fire_count, 1);
    }

    #[core::prelude::v1::test]
    fn sets_values_only_when_type_matches() {
        let mut r = rive();
        assert!(set_input_value(&mut r, "hover", RiveInputValue::Bool(true)));
        assert!(!set_input_value(&mut r, "hover", RiveInputValue::Number(1.0)));
        assert!(!set_input_value(&mut r, "click", RiveInputValue::Bool(true)));
        assert_eq!(r.state_machines[1].inputs[0].value, Some(RiveInputValue::Bool(true)));
    }
}