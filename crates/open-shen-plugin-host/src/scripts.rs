//! The `ScriptLib` names plugins define, checked once every plugin of the game has loaded.

use tracing::error;

use crate::host::{LoadError, PluginHost};

impl PluginHost {
    /// Refuses each plugin defining a name `reserved` holds or another plugin defines too.
    pub fn refuse_definitions(&mut self, reserved: impl Fn(&str) -> bool) {
        let defined: Vec<Vec<String>> = self
            .plugins
            .iter()
            .map(|plugin| plugin.registrations().scripts().to_vec())
            .collect();

        let mut refused = Vec::new();
        for (index, names) in defined.iter().enumerate() {
            let conflict = names
                .iter()
                .find_map(|name| self.conflict(&defined, index, name, &reserved));
            if let Some(error) = conflict {
                refused.push((index, error));
            }
        }

        for (index, error) in refused.into_iter().rev() {
            let plugin = self.plugins.remove(index);
            drop(self.services.remove(index));
            error!("plugin {} refused to load: {error}", plugin.id());
            self.failed.push((plugin.id().to_string(), error));
        }
    }

    fn conflict(
        &self,
        defined: &[Vec<String>],
        index: usize,
        name: &str,
        reserved: &impl Fn(&str) -> bool,
    ) -> Option<LoadError> {
        if reserved(name) {
            return Some(LoadError::ReservedScript(name.to_owned()));
        }

        let other = (0..defined.len())
            .find(|&other| other != index && defined[other].iter().any(|held| held == name))?;

        Some(LoadError::SharedScript {
            name: name.to_owned(),
            other: self.plugins[other].id().to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Loaded, TestPlugins, clock};
    use crate::wit::script::Host as _;
    use crate::wit::types::{HostError, InstanceKind};

    const DEFINE: &str = "script.define.pluginsum";
    const DEFINE_ANY: &str = "script.define.*";

    /// The `script_define` fixture as plugin `id`, defining the names listed in `names`.
    fn define(plugins: &mut TestPlugins, id: &str, names: &str) {
        let requires = format!("requires = [\"{DEFINE_ANY}\"]");
        plugins.add(id, "script_define", &requires, DEFINE_ANY);
        plugins.operator(id).config = names.into();
    }

    fn reserved(name: &str) -> bool {
        name == "GetGroupVariableValue"
    }

    fn ids(host: &PluginHost) -> Vec<String> {
        host.plugins()
            .iter()
            .map(|plugin| plugin.id().to_string())
            .collect()
    }

    fn refused(host: &PluginHost) -> Vec<&str> {
        host.failed().iter().map(|(id, _)| id.as_str()).collect()
    }

    #[test]
    fn the_service_init_records_the_names_it_defines() {
        let mut plugins = TestPlugins::new("define-records");
        define(&mut plugins, "summer", "PluginSum");
        let host = plugins.host();

        assert_eq!(host.plugins()[0].registrations().scripts(), ["PluginSum"]);
    }

    #[test]
    fn a_name_the_server_binds_refuses_its_plugin() {
        let mut plugins = TestPlugins::new("define-reserved");
        plugins.add("noop", "noop", "", "");
        define(&mut plugins, "taker", "GetGroupVariableValue");
        let mut host = plugins.host();

        host.refuse_definitions(reserved);

        assert_eq!(ids(&host), ["noop"]);
        assert_eq!(refused(&host), ["taker"]);
        assert!(matches!(host.failed()[0].1, LoadError::ReservedScript(_)));
    }

    #[test]
    fn a_name_two_plugins_define_refuses_both() {
        let mut plugins = TestPlugins::new("define-shared");
        plugins.add("noop", "noop", "", "");
        define(&mut plugins, "first", "PluginSum");
        define(&mut plugins, "second", "PluginSum");
        let mut host = plugins.host();

        host.refuse_definitions(reserved);

        assert_eq!(ids(&host), ["noop"]);
        let mut refused = refused(&host);
        refused.sort_unstable();
        assert_eq!(refused, ["first", "second"]);
    }

    #[test]
    fn define_outside_the_service_init_or_without_its_node_is_refused() {
        let loaded = Loaded::new("define-node", "noop", &[DEFINE]);
        let mut service = loaded.plugin().instance(InstanceKind::Service, clock());

        let from_world = loaded
            .world(1)
            .call(|_, store| Ok(store.data_mut().define("PluginSum".into())));
        let ungranted = service.call(|_, store| {
            let state = store.data_mut();
            state.in_init = true;
            Ok(state.define("PluginMul".into()))
        });

        assert!(matches!(from_world, Ok(Err(HostError::WrongInstance))));
        let denied = "script.define.pluginmul";
        assert!(matches!(ungranted, Ok(Err(HostError::Denied(node))) if node == denied));
    }
}
