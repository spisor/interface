include!(concat!(env!("OUT_DIR"), "/components.rs"));

#[cfg(test)]
mod tests {
    use super::Component;

    #[test]
    fn every_component_of_ui_h_is_generated() {
        assert_eq!(Component::ALL.len(), 30);
    }

    #[test]
    fn a_component_is_found_by_its_lower_snake_case_name() {
        assert_eq!(Component::from_name("key_value"), Some(Component::KeyValue));
        assert_eq!(Component::from_name("stack"), Some(Component::Stack));
        assert_eq!(Component::from_name("KEY_VALUE"), None);
    }

    #[test]
    fn a_component_keeps_the_number_ui_h_gives_it() {
        assert_eq!(Component::Stack as u32, 1);
        assert_eq!(Component::Unavailable as u32, 30);
    }
}
