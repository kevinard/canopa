mod icon_rule_tests {
    use super::super::*;

    #[test]
    fn icon_rules_select_highest_threshold_at_or_below_value() {
        let rules = IconRulesConfig {
            states: std::collections::HashMap::new(),
            thresholds: vec![
                IconThreshold {
                    at: 10.0,
                    icon: "low".into(),
                },
                IconThreshold {
                    at: 50.0,
                    icon: "mid".into(),
                },
                IconThreshold {
                    at: 90.0,
                    icon: "high".into(),
                },
            ],
        };

        assert_eq!(rules.icon_for_value(65.0), Some("mid"));
    }

    #[test]
    fn icon_rules_return_none_below_lowest_threshold() {
        let rules = IconRulesConfig {
            states: std::collections::HashMap::new(),
            thresholds: vec![IconThreshold {
                at: 10.0,
                icon: "low".into(),
            }],
        };

        assert_eq!(rules.icon_for_value(9.0), None);
    }

    #[test]
    fn icon_rules_state_takes_precedence_over_value() {
        let mut states = std::collections::HashMap::new();
        states.insert("charging".into(), "plug".into());
        let rules = IconRulesConfig {
            states,
            thresholds: vec![IconThreshold {
                at: 10.0,
                icon: "low".into(),
            }],
        };

        assert_eq!(
            rules.icon_for_state_or_value(Some("charging"), Some(15.0)),
            Some("plug")
        );
    }
}

#[allow(clippy::field_reassign_with_default)]
mod config_tests {
    use super::super::*;
    use iced_exwlshell::reexport::Anchor;

    #[test]
    fn known_module_types_include_all_config_facing_names() {
        for name in [
            "battery",
            "button",
            "clock",
            "focused-window",
            "network",
            "script",
            "tray",
            "volume",
            "workspaces",
        ] {
            assert!(
                is_known_config_module_type(name),
                "missing known module type {name:?}"
            );
        }
    }

    #[test]
    fn parse_default_config_succeeds() {
        let config = parse::parse(defaults::DEFAULT_CONFIG).unwrap();
        assert_eq!(config.bars.len(), 1);
        assert_eq!(config.bars[0].collapsed_width, 64);
        assert_eq!(config.bars[0].margin.left, canopa_theme::Pixels::whole(12));
        assert_eq!(config.bars[0].margin.right, canopa_theme::Pixels::whole(0));
        assert_eq!(
            crate::surface::bar_geometry::BarGeometry::reservation(&config.bars[0]),
            76
        );
        // UX-DR18: zone assignments
        assert_eq!(
            config.bars[0].modules.start,
            vec!["launcher", "overview", "workspaces", "taskbar"]
        );
        assert!(config.bars[0].modules.center.is_empty());
        // The shipped bar shows status at a glance: tray, recordings,
        // network, volume and battery (hidden without a battery) sit above the existing controls.
        assert_eq!(
            config.bars[0].modules.end,
            vec![
                "tray",
                "privacy",
                "network",
                "volume",
                "battery",
                "notifications",
                "clock"
            ]
        );
        // Include the optional minimap without putting it on the default rail.
        assert_eq!(config.modules.len(), 27);
        let taskbar = config
            .modules
            .iter()
            .find(|module| module.name == "taskbar")
            .expect("taskbar module");
        assert!(matches!(
            &taskbar.params,
            crate::config::ModuleParams::Taskbar(config)
                if config.pinned.first().map(String::as_str) == Some("org.canopa.Files.desktop")
        ));
        let names: Vec<&str> = config.modules.iter().map(|m| m.name.as_str()).collect();
        assert!(names.contains(&"workspaces"));
        assert!(names.contains(&"focused-window"));
        assert!(names.contains(&"minimap"));
        assert!(names.contains(&"volume"));
        assert!(names.contains(&"network"));
        assert!(names.contains(&"battery"));
        assert!(names.contains(&"clock"));
        assert!(names.contains(&"notifications"));
        assert!(names.contains(&"bluetooth"));
        assert!(names.contains(&"power-and-brightness"));
        let tray = config.modules.iter().find(|m| m.name == "tray").unwrap();
        assert_eq!(tray.module_type, "tray");
        assert_eq!(tray.params, ModuleParams::Tray(TrayConfig::default()));
    }

    #[test]
    fn missing_bar_section_uses_defaults() {
        // Empty input falls back to a single default bar.
        let config = parse::parse("").unwrap();
        assert_eq!(config.bars[0].collapsed_width, 48);
    }

    fn load_text(text: &str) -> Config {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config.kdl");
        std::fs::write(&path, text).unwrap();
        load(&canopa_config::Request::common(&path), false)
            .unwrap()
            .0
    }

    #[test]
    fn shell_block_inherits_what_it_leaves_out() {
        let defaults = load(&canopa_config::Request::Defaults, false).unwrap().0;
        let config = load_text(
            "schema-version 1\nshell { menus { menu \"Applications\" { item \"Mine\" { open-panel; }; }; }; }\n",
        );
        // Names and layouts only: labels follow a locale other tests may switch.
        let layouts = |config: &Config| {
            config
                .bars
                .iter()
                .map(|bar| (bar.name.clone(), bar.modules.clone()))
                .collect::<Vec<_>>()
        };
        let modules = |config: &Config| {
            config
                .modules
                .iter()
                .map(|module| module.name.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(layouts(&config), layouts(&defaults));
        assert_eq!(modules(&config), modules(&defaults));
        let applications = config
            .menus
            .iter()
            .filter(|menu| menu.name == "Applications");
        assert_eq!(
            applications
                .map(|menu| menu.items.len())
                .collect::<Vec<_>>(),
            [1]
        );
        assert!(config.menus.iter().any(|menu| menu.name == "Power"));

        // Declared bars replace the default ones; modules still merge by name.
        let config = load_text(
            "schema-version 1\nshell { bar \"top\" { edge \"top\"; modules { start \"launcher\"; }; }; }\n",
        );
        assert_eq!(config.bars.len(), 1);
        assert_eq!(config.bars[0].name, "top");
        assert!(
            config
                .modules
                .iter()
                .any(|module| module.name == "launcher")
        );
    }

    #[test]
    fn edge_left_gives_correct_anchor() {
        let edge = Edge::Left;
        let anchor = edge.anchor();
        assert!(anchor.contains(Anchor::Left));
        assert!(anchor.contains(Anchor::Top));
        assert!(anchor.contains(Anchor::Bottom));
    }

    #[test]
    fn validate_rejects_collapsed_width_below_2() {
        for w in [0u32, 1u32] {
            let mut config = Config::default();
            config.bars[0].collapsed_width = w;
            let err = validate(&config).unwrap_err();
            let msg = err.to_string();
            assert!(
                msg.contains("collapsed-width:"),
                "collapsed_width={w}: expected 'collapsed-width:' in message, got: {msg}"
            );
            assert!(
                msg.contains("Expected:"),
                "collapsed_width={w}: expected 'Expected:' in message, got: {msg}"
            );
        }
    }

    #[test]
    fn validate_accepts_collapsed_width_at_minimum() {
        let mut config = Config::default();
        config.bars[0].collapsed_width = 2;
        assert!(validate(&config).is_ok());
    }

    #[test]
    fn validate_rejects_panel_width_above_max_width() {
        let mut config = Config::default();
        config.bars[0].panel.width = Some(900);
        config.bars[0].panel.max_width = Some(800);

        let err = validate(&config).unwrap_err();
        let msg = err.to_string();

        assert!(msg.contains("panel.width"), "got: {msg}");
        assert!(msg.contains("max-width"), "got: {msg}");
    }

    #[test]
    fn validate_rejects_panel_height_above_max_height() {
        let mut config = Config::default();
        config.bars[0].panel.height = Some(900);
        config.bars[0].panel.max_height = Some(800);

        let err = validate(&config).unwrap_err();
        let msg = err.to_string();

        assert!(msg.contains("panel.height"), "got: {msg}");
        assert!(msg.contains("max-height"), "got: {msg}");
    }

    #[test]
    fn validate_unknown_module_name_errors() {
        let mut config = Config::default();
        config.modules = vec![ModuleConfig {
            name: "volumee".into(),
            module_type: "volumee".into(),
            params: ModuleParams::None,
            actions: crate::config::ModuleActionsConfig::default(),
        }];
        let err = validate(&config).unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.starts_with("modules[0].type:"),
            "expected 'modules[0].type:' prefix, got: {msg}"
        );
        assert!(
            msg.contains("volumee"),
            "expected module name in error, got: {msg}"
        );
    }

    #[test]
    fn validate_known_module_name_passes() {
        let mut config = Config::default();
        config.modules = vec![ModuleConfig {
            name: "clock".into(),
            module_type: "clock".into(),
            params: ModuleParams::None,
            actions: crate::config::ModuleActionsConfig::default(),
        }];
        assert!(validate(&config).is_ok());
    }

    #[test]
    fn validate_tray_module_type_passes() {
        let mut config = Config::default();
        config.modules = vec![ModuleConfig {
            name: "tray".into(),
            module_type: "tray".into(),
            params: ModuleParams::Tray(TrayConfig::default()),
            actions: crate::config::ModuleActionsConfig::default(),
        }];
        assert!(validate(&config).is_ok());
    }

    #[test]
    fn validate_error_includes_expected_list() {
        let mut config = Config::default();
        config.modules = vec![ModuleConfig {
            name: "unknown".into(),
            module_type: "unknown".into(),
            params: ModuleParams::None,
            actions: crate::config::ModuleActionsConfig::default(),
        }];
        let err = validate(&config).unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.contains("Expected one of:"),
            "expected 'Expected one of:' in: {msg}"
        );
        assert!(
            msg.contains("clock"),
            "expected 'clock' in expected list: {msg}"
        );
    }

    #[test]
    fn validate_error_index_reflects_position() {
        let mut config = Config::default();
        config.modules = vec![
            ModuleConfig {
                name: "clock".into(),
                module_type: "clock".into(),
                params: ModuleParams::None,
                actions: crate::config::ModuleActionsConfig::default(),
            },
            ModuleConfig {
                name: "bad-module".into(),
                module_type: "bad-module".into(),
                params: ModuleParams::None,
                actions: crate::config::ModuleActionsConfig::default(),
            },
        ];
        let err = validate(&config).unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.starts_with("modules[1].type:"),
            "expected 'modules[1].type:' prefix, got: {msg}"
        );
    }

    #[test]
    fn clock_config_default_formats() {
        let cfg = ClockConfig::default();
        assert_eq!(cfg.time_format, None);
        assert_eq!(cfg.date_format, None);
    }

    #[test]
    fn module_params_clock_stores_config() {
        let params = ModuleParams::Clock(ClockConfig {
            time_format: Some("%I:%M %p".into()),
            date_format: Some("%Y-%m-%d".into()),
            format: FormatConfig::default(),
            content_rotation: ContentRotation::None,
            tooltip: TooltipSetting::Default,
        });
        match params {
            ModuleParams::Clock(cfg) => {
                assert_eq!(cfg.time_format.as_deref(), Some("%I:%M %p"));
                assert_eq!(cfg.date_format.as_deref(), Some("%Y-%m-%d"));
            }
            _ => panic!("expected ModuleParams::Clock"),
        }
    }

    #[test]
    fn script_config_stores_command_and_interval() {
        let cfg = ScriptConfig {
            command: ConfiguredCommand::shell_for_test("echo hi"),
            mode: crate::config::ScriptMode::Polled { interval: 10 },
            format: FormatConfig::default(),
            content_rotation: ContentRotation::None,
            tooltip: TooltipSetting::Default,
        };
        assert_eq!(cfg.command, ConfiguredCommand::shell_for_test("echo hi"));
        assert_eq!(cfg.mode, crate::config::ScriptMode::Polled { interval: 10 });
    }

    #[test]
    fn module_params_script_stores_config() {
        let params = ModuleParams::Script(ScriptConfig {
            command: ConfiguredCommand::shell_for_test("date"),
            mode: crate::config::ScriptMode::Polled { interval: 30 },
            format: FormatConfig::default(),
            content_rotation: ContentRotation::None,
            tooltip: TooltipSetting::Default,
        });
        match params {
            ModuleParams::Script(cfg) => {
                assert_eq!(cfg.command, ConfiguredCommand::shell_for_test("date"));
                assert_eq!(cfg.mode, crate::config::ScriptMode::Polled { interval: 30 });
            }
            _ => panic!("expected ModuleParams::Script"),
        }
    }

    #[test]
    fn button_config_stores_fields() {
        let cfg = ButtonConfig {
            label: "Launch Terminal".into(),
            icon: ">".into(),
            format: FormatConfig::default(),
            content_rotation: ContentRotation::None,
            tooltip: TooltipSetting::Default,
        };
        assert_eq!(cfg.label, "Launch Terminal");
        assert_eq!(cfg.icon, ">");
    }

    #[test]
    fn module_params_button_stores_config() {
        let params = ModuleParams::Button(ButtonConfig {
            label: "launch".into(),
            icon: ">".into(),
            format: FormatConfig::default(),
            content_rotation: ContentRotation::None,
            tooltip: TooltipSetting::Default,
        });
        match params {
            ModuleParams::Button(cfg) => {
                assert_eq!(cfg.label, "launch");
                assert_eq!(cfg.icon, ">");
            }
            _ => panic!("expected ModuleParams::Button"),
        }
    }

    // --- Story 9.1: Named bar sections with output targeting ---

    #[test]
    fn bars_for_output_all_matches_any_output() {
        let config = Config::default();
        let bars = config.bars_for_output("DP-1");
        assert_eq!(bars.len(), 1);
        assert_eq!(bars[0].name, "main");
    }

    #[test]
    fn bars_for_output_specific_name_matches_only_that_output() {
        let mut config = Config::default();
        config.bars = vec![
            BarConfig {
                name: "main".into(),
                ..BarConfig::default()
            },
            BarConfig {
                name: "side".into(),
                output_target: crate::config::OutputTarget::Include(vec!["DP-1".into()]),
                ..BarConfig::default()
            },
        ];
        let bars = config.bars_for_output("DP-1");
        assert_eq!(bars.len(), 2); // both "main" (all) and "side" (DP-1)
        let bars_edp = config.bars_for_output("eDP-1");
        assert_eq!(bars_edp.len(), 1); // only "main"
    }

    #[test]
    fn bars_for_output_no_all_bars_specific_output_not_connected() {
        let mut config = Config::default();
        config.bars = vec![BarConfig {
            name: "side".into(),
            output_target: crate::config::OutputTarget::Include(vec!["DP-1".into()]),
            ..BarConfig::default()
        }];
        let bars = config.bars_for_output("eDP-1");
        assert!(bars.is_empty());
    }

    #[test]
    fn bars_for_output_empty_string_matches_only_all() {
        // Empty output names follow the same Output Target matching rules as named Outputs.
        let config = Config::default();
        let bars = config.bars_for_output("");
        assert_eq!(bars.len(), 1);
        assert_eq!(bars[0].output_target, OutputTarget::All);
    }

    #[test]
    fn validate_duplicate_bar_name_errors() {
        let config = Config {
            appearance: Default::default(),
            osd: Default::default(),
            windows: Default::default(),
            templates: Default::default(),
            element_ui: Default::default(),
            bars: vec![
                BarConfig {
                    name: "main".into(),
                    ..BarConfig::default()
                },
                BarConfig {
                    name: "main".into(),
                    output_target: crate::config::OutputTarget::Include(vec!["DP-1".into()]),
                    ..BarConfig::default()
                },
            ],
            modules: vec![],
            menus: vec![],
            panel_providers: vec![],
        };
        let err = validate(&config).unwrap_err();
        assert!(err.to_string().contains("duplicate name"), "got: {err}");
    }

    #[test]
    fn validate_bar_collapsed_width_too_small_errors() {
        let config = Config {
            appearance: Default::default(),
            osd: Default::default(),
            windows: Default::default(),
            templates: Default::default(),
            element_ui: Default::default(),
            bars: vec![BarConfig {
                name: "x".into(),
                collapsed_width: 1,
                ..BarConfig::default()
            }],
            modules: vec![],
            menus: vec![],
            panel_providers: vec![],
        };
        let err = validate(&config).unwrap_err();
        assert!(err.to_string().contains("collapsed-width"), "got: {err}");
    }

    fn clock_module(name: &str) -> ModuleConfig {
        ModuleConfig {
            name: name.into(),
            module_type: "clock".into(),
            params: ModuleParams::Clock(ClockConfig::default()),
            actions: ModuleActionsConfig::default(),
        }
    }

    fn script_module(name: &str) -> ModuleConfig {
        ModuleConfig {
            name: name.into(),
            module_type: "script".into(),
            params: ModuleParams::Script(ScriptConfig {
                command: ConfiguredCommand::argv_for_test("date", vec![]),
                mode: crate::config::ScriptMode::Polled { interval: 60 },
                format: FormatConfig::default(),
                content_rotation: ContentRotation::None,
                tooltip: TooltipSetting::Default,
            }),
            actions: ModuleActionsConfig::default(),
        }
    }

    #[test]
    fn validate_duplicate_module_name_errors() {
        let config = Config {
            modules: vec![clock_module("local-clock"), script_module("local-clock")],
            ..Config::default()
        };

        let err = validate(&config).unwrap_err();
        assert!(err.to_string().contains("duplicate name"), "got: {err}");
        assert!(err.to_string().contains("local-clock"), "got: {err}");
    }

    #[test]
    fn validate_reserved_module_name_must_match_kind() {
        let config = Config {
            modules: vec![script_module("clock")],
            ..Config::default()
        };

        let err = validate(&config).unwrap_err();
        assert!(err.to_string().contains("reserved"), "got: {err}");
        assert!(err.to_string().contains("clock"), "got: {err}");
    }

    #[test]
    fn validate_reserved_module_name_with_matching_kind_passes() {
        let config = Config {
            modules: vec![clock_module("clock")],
            ..Config::default()
        };

        validate(&config).unwrap();
    }

    #[test]
    fn validate_unknown_module_placement_errors() {
        let mut config = Config::default();
        config.bars[0].modules.start = vec!["utc".into()];

        let err = validate(&config).unwrap_err();
        assert!(err.to_string().contains("unknown module"), "got: {err}");
        assert!(err.to_string().contains("utc"), "got: {err}");
    }

    #[test]
    fn validate_non_synthesizable_builtin_placement_errors() {
        let mut config = Config::default();
        config.bars[0].modules.start = vec!["script".into()];

        let err = validate(&config).unwrap_err();
        assert!(err.to_string().contains("must be declared"), "got: {err}");
        assert!(err.to_string().contains("script"), "got: {err}");
    }

    #[test]
    fn validate_duplicate_resolved_module_within_one_bar_errors() {
        let mut config = Config::default();
        config.bars[0].modules.start = vec!["clock".into()];
        config.bars[0].modules.end = vec!["clock".into()];

        let err = validate(&config).unwrap_err();
        assert!(
            err.to_string().contains("placed more than once"),
            "got: {err}"
        );
        assert!(err.to_string().contains("clock"), "got: {err}");
    }

    #[test]
    fn validate_duplicate_resolved_module_within_one_bar_panel_errors() {
        let mut config = Config::default();
        config.bars[0].panel.modules.start = vec!["clock".into()];
        config.bars[0].panel.modules.end = vec!["clock".into()];

        let err = validate(&config).unwrap_err();
        assert!(err.to_string().contains("bar.main.panel"), "got: {err}");
        assert!(
            err.to_string().contains("placed more than once"),
            "got: {err}"
        );
        assert!(err.to_string().contains("clock"), "got: {err}");
    }

    #[test]
    fn validate_duplicate_menu_name_errors() {
        let config = Config {
            menus: vec![
                MenuConfig {
                    name: "main".into(),
                    title: None,
                    show_icons: false,
                    prompt: None,
                    source: None,
                    items: vec![],
                },
                MenuConfig {
                    name: "main".into(),
                    title: None,
                    show_icons: false,
                    prompt: None,
                    source: None,
                    items: vec![],
                },
            ],
            ..Config::default()
        };

        let err = validate(&config).unwrap_err();
        assert!(err.to_string().contains("duplicate menu"), "got: {err}");
        assert!(err.to_string().contains("main"), "got: {err}");
    }

    #[test]
    fn validate_open_menu_missing_errors() {
        let config = Config {
            modules: vec![ModuleConfig {
                name: "clock".into(),
                module_type: "clock".into(),
                params: ModuleParams::Clock(ClockConfig::default()),
                actions: ModuleActionsConfig {
                    bindings: vec![ActionBinding {
                        trigger: ActionTrigger::Click,
                        action: PanelAction::OpenMenu("missing".into()),
                    }],
                },
            }],
            ..Config::default()
        };

        let err = validate(&config).unwrap_err();
        assert!(err.to_string().contains("missing"), "got: {err}");
        assert!(err.to_string().contains("menu"), "got: {err}");
    }

    #[test]
    fn validate_open_provider_missing_errors() {
        let config = Config {
            modules: vec![ModuleConfig {
                name: "network".into(),
                module_type: "network".into(),
                params: ModuleParams::Network(NetworkConfig::default()),
                actions: ModuleActionsConfig {
                    bindings: vec![ActionBinding {
                        trigger: ActionTrigger::Click,
                        action: PanelAction::OpenProvider("missing".into()),
                    }],
                },
            }],
            ..Config::default()
        };

        let err = validate(&config).unwrap_err();
        assert!(err.to_string().contains("missing"), "got: {err}");
        assert!(err.to_string().contains("provider"), "got: {err}");
    }

    #[test]
    fn validate_open_provider_accepts_builtin_wifi_provider() {
        let config = Config {
            modules: vec![ModuleConfig {
                name: "network".into(),
                module_type: "network".into(),
                params: ModuleParams::Network(NetworkConfig::default()),
                actions: ModuleActionsConfig {
                    bindings: vec![ActionBinding {
                        trigger: ActionTrigger::Click,
                        action: PanelAction::OpenProvider("wifi".into()),
                    }],
                },
            }],
            ..Config::default()
        };

        validate(&config).unwrap();
    }

    #[test]
    fn validate_network_default_provider_unknown_name_errors() {
        let mut network = NetworkConfig::default();
        network.default_provider = Some("missing".into());
        let config = Config {
            modules: vec![ModuleConfig {
                name: "network".into(),
                module_type: "network".into(),
                params: ModuleParams::Network(network),
                actions: ModuleActionsConfig::default(),
            }],
            ..Config::default()
        };

        let err = validate(&config).unwrap_err();
        assert!(err.to_string().contains("missing"), "got: {err}");
        assert!(err.to_string().contains("provider"), "got: {err}");
    }

    #[test]
    fn validate_open_menu_accepts_source_menu() {
        let mut config = Config::default();
        config.menus = vec![MenuConfig {
            name: "apps".into(),
            title: None,
            show_icons: false,
            prompt: None,
            source: Some(MenuSourceConfig {
                kind: MenuSourceKind::InstalledApps,
            }),
            items: vec![],
        }];
        config.bars[0].actions.bindings.push(ActionBinding {
            trigger: ActionTrigger::Click,
            action: PanelAction::OpenMenu("apps".into()),
        });

        validate(&config).unwrap();
    }

    #[test]
    fn validate_same_module_across_different_bars_passes() {
        let config = Config {
            bars: vec![
                BarConfig {
                    name: "left".into(),
                    modules: BarModules {
                        start: vec!["clock".into()],
                        ..BarModules::default()
                    },
                    ..BarConfig::default()
                },
                BarConfig {
                    name: "right".into(),
                    modules: BarModules {
                        end: vec!["clock".into()],
                        ..BarModules::default()
                    },
                    ..BarConfig::default()
                },
            ],
            ..Config::default()
        };

        validate(&config).unwrap();
    }

    // --- Additional Story 9.1 config tests ---

    #[test]
    fn bar_config_default_name_is_main() {
        assert_eq!(BarConfig::default().name, "main");
    }

    #[test]
    fn bar_config_default_output_target_is_all() {
        assert_eq!(BarConfig::default().output_target, OutputTarget::All);
    }

    #[test]
    fn config_default_has_one_bar() {
        assert_eq!(Config::default().bars.len(), 1);
    }

    #[test]
    fn config_default_bar_name_is_main() {
        assert_eq!(Config::default().bars[0].name, "main");
    }

    #[test]
    fn config_default_bar_output_target_is_all() {
        assert_eq!(Config::default().bars[0].output_target, OutputTarget::All);
    }

    #[test]
    fn bars_for_output_all_targets_any_named_output() {
        let config = Config::default();
        // "all" should match any output name
        assert_eq!(config.bars_for_output("eDP-1").len(), 1);
        assert_eq!(config.bars_for_output("HDMI-A-1").len(), 1);
        assert_eq!(config.bars_for_output("DP-2").len(), 1);
    }

    #[test]
    fn bars_for_output_multiple_all_bars_returns_all() {
        let config = Config {
            appearance: Default::default(),
            osd: Default::default(),
            windows: Default::default(),
            templates: Default::default(),
            element_ui: Default::default(),
            bars: vec![
                BarConfig {
                    name: "a".into(),
                    ..BarConfig::default()
                },
                BarConfig {
                    name: "b".into(),
                    ..BarConfig::default()
                },
            ],
            modules: vec![],
            menus: vec![],
            panel_providers: vec![],
        };
        let bars = config.bars_for_output("eDP-1");
        assert_eq!(bars.len(), 2);
    }

    #[test]
    fn bars_for_output_mixed_returns_both_matching() {
        let config = Config {
            appearance: Default::default(),
            osd: Default::default(),
            windows: Default::default(),
            templates: Default::default(),
            element_ui: Default::default(),
            bars: vec![
                BarConfig {
                    name: "main".into(),
                    ..BarConfig::default()
                },
                BarConfig {
                    name: "extra".into(),
                    output_target: crate::config::OutputTarget::Include(vec!["eDP-1".into()]),
                    ..BarConfig::default()
                },
                BarConfig {
                    name: "other".into(),
                    output_target: crate::config::OutputTarget::Include(vec!["DP-1".into()]),
                    ..BarConfig::default()
                },
            ],
            modules: vec![],
            menus: vec![],
            panel_providers: vec![],
        };
        let bars = config.bars_for_output("eDP-1");
        assert_eq!(bars.len(), 2); // "main" (all) + "extra" (eDP-1)
        let names: Vec<&str> = bars.iter().map(|b| b.name.as_str()).collect();
        assert!(names.contains(&"main"));
        assert!(names.contains(&"extra"));
        assert!(!names.contains(&"other"));
    }

    #[test]
    fn bars_for_output_include_target_matches_exact_case_sensitive_names() {
        let config = Config {
            appearance: Default::default(),
            osd: Default::default(),
            windows: Default::default(),
            templates: Default::default(),
            element_ui: Default::default(),
            bars: vec![BarConfig {
                name: "external".into(),
                output_target: OutputTarget::Include(vec!["DP-1".into(), "HDMI-A-1".into()]),
                ..BarConfig::default()
            }],
            modules: vec![],
            menus: vec![],
            panel_providers: vec![],
        };

        assert_eq!(config.bars_for_output("DP-1").len(), 1);
        assert_eq!(config.bars_for_output("dp-1").len(), 0);
        assert_eq!(config.bars_for_output("eDP-1").len(), 0);
    }

    #[test]
    fn bars_for_output_exclude_target_matches_exact_case_sensitive_names() {
        let config = Config {
            appearance: Default::default(),
            osd: Default::default(),
            windows: Default::default(),
            templates: Default::default(),
            element_ui: Default::default(),
            bars: vec![BarConfig {
                name: "not-laptop".into(),
                output_target: OutputTarget::Exclude(vec!["eDP-1".into()]),
                ..BarConfig::default()
            }],
            modules: vec![],
            menus: vec![],
            panel_providers: vec![],
        };

        assert_eq!(config.bars_for_output("DP-1").len(), 1);
        assert_eq!(config.bars_for_output("edp-1").len(), 1);
        assert_eq!(config.bars_for_output("eDP-1").len(), 0);
    }

    #[test]
    fn bars_for_output_preserves_order() {
        let config = Config {
            appearance: Default::default(),
            osd: Default::default(),
            windows: Default::default(),
            templates: Default::default(),
            element_ui: Default::default(),
            bars: vec![
                BarConfig {
                    name: "first".into(),
                    ..BarConfig::default()
                },
                BarConfig {
                    name: "second".into(),
                    ..BarConfig::default()
                },
                BarConfig {
                    name: "third".into(),
                    ..BarConfig::default()
                },
            ],
            modules: vec![],
            menus: vec![],
            panel_providers: vec![],
        };
        let bars = config.bars_for_output("DP-1");
        assert_eq!(bars[0].name, "first");
        assert_eq!(bars[1].name, "second");
        assert_eq!(bars[2].name, "third");
    }

    #[test]
    fn validate_multiple_bars_no_duplicate_names_passes() {
        let config = Config {
            appearance: Default::default(),
            osd: Default::default(),
            windows: Default::default(),
            templates: Default::default(),
            element_ui: Default::default(),
            bars: vec![
                BarConfig {
                    name: "main".into(),
                    ..BarConfig::default()
                },
                BarConfig {
                    name: "side".into(),
                    output_target: crate::config::OutputTarget::Include(vec!["DP-1".into()]),
                    ..BarConfig::default()
                },
            ],
            modules: vec![],
            menus: vec![],
            panel_providers: vec![],
        };
        assert!(validate(&config).is_ok());
    }

    #[test]
    fn validate_duplicate_name_error_includes_bar_name() {
        let config = Config {
            appearance: Default::default(),
            osd: Default::default(),
            windows: Default::default(),
            templates: Default::default(),
            element_ui: Default::default(),
            bars: vec![
                BarConfig {
                    name: "side".into(),
                    ..BarConfig::default()
                },
                BarConfig {
                    name: "side".into(),
                    output_target: crate::config::OutputTarget::Include(vec!["DP-1".into()]),
                    ..BarConfig::default()
                },
            ],
            modules: vec![],
            menus: vec![],
            panel_providers: vec![],
        };
        let err = validate(&config).unwrap_err();
        assert!(err.to_string().contains("side"), "got: {err}");
    }

    #[test]
    fn bars_for_output_case_sensitive() {
        let config = Config {
            appearance: Default::default(),
            osd: Default::default(),
            windows: Default::default(),
            templates: Default::default(),
            element_ui: Default::default(),
            bars: vec![BarConfig {
                name: "main".into(),
                output_target: crate::config::OutputTarget::Include(vec!["dp-1".into()]),
                ..BarConfig::default()
            }],
            modules: vec![],
            menus: vec![],
            panel_providers: vec![],
        };
        // "DP-1" (uppercase) does not match "dp-1" (lowercase)
        assert!(config.bars_for_output("DP-1").is_empty());
        assert_eq!(config.bars_for_output("dp-1").len(), 1);
    }

    #[test]
    fn state_selectors_per_module() {
        use crate::config::states;
        assert_eq!(
            states::NETWORK,
            &["full", "limited", "none", "unknown", "connected", "portal"]
        );
        assert_eq!(
            states::WORKSPACES,
            &["focused", "active", "inactive", "urgent"]
        );
        assert!(states::EMPTY.is_empty());
    }
}

#[test]
fn appearance_geometry_and_local_overrides_prepare_as_one_candidate() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.kdl");
    let source = r##"schema-version 1
appearance { ui { bar { padding 2; }; }; }
shell {
    bar "main" {
        edge "top"
        thickness 40
        length "75%"
        align "center"
        margin 10 20 4 30
        reserve-space #false
        ui { border width=2 color="accent"; radius 10; }
        panel { ui { padding 24; }; }
        modules { center "clock"; }
    }
    modules { module "clock" { ui { foreground "#ff0000"; }; }; }
}
"##;
    std::fs::write(&path, source).unwrap();
    let (config, _) = super::load(&canopa_config::Request::common(&path), false).unwrap();
    let bar = &config.bars[0];
    assert_eq!(bar.length, super::BarLength::Percent(7500));
    assert_eq!(bar.align, super::BarAlignment::Center);
    assert_eq!(bar.outer_margins(), (10, 4, 30, 20));
    assert!(!bar.reserve_space);
    assert_eq!(bar.ui.radius.unwrap()[0].px(), 10.0);
    assert!(config.element_ui.modules.contains_key("clock"));
    for invalid in [
        source.replace("thickness 40", "thickness 40; collapsed-width 30"),
        source.replace("padding 2", "padding 30"),
        source.replace("length \"75%\"", "length \"101%\""),
    ] {
        std::fs::write(&path, invalid).unwrap();
        assert!(super::load(&canopa_config::Request::common(&path), false).is_err());
    }
}
