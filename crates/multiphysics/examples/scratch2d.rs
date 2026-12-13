use multiphysics::StationModel2D;

fn show(m: &StationModel2D, label: &str) {
    println!(
        "{label:28} t={:6.1}ms depth={:7.1}um melt={:7.1}um width={:7.1}um khR={:6.1}um peak={:7.1}C rec={:9.1}Pa sp={:.3} pore={} bt={} rim={} vap={:8.3}W",
        m.time_s() * 1e3,
        m.depth_um(),
        m.melt_pool_depth_um(),
        m.melt_pool_width_um(),
        m.keyhole_radius_um(),
        m.temperature_c(),
        m.recoil_pressure_pa(),
        m.spatter_rate(),
        m.pore_risk(),
        m.blow_through(),
        m.pool_at_rim(),
        m.vapour_loss_w(),
    );
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mode = args.get(1).cloned().unwrap_or_default();
    match mode.as_str() {
        "power" => {
            for p in [200.0, 400.0, 650.0, 800.0, 1000.0, 1200.0, 1600.0, 2400.0] {
                let mut m = StationModel2D::alcu_tab();
                let t0 = std::time::Instant::now();
                m.advance_for_s(p, 175.0, 0.02);
                show(&m, &format!("{p} W"));
                println!("   ({:?})", t0.elapsed());
            }
        }
        "speed" => {
            for v in [50.0, 100.0, 175.0, 300.0, 500.0] {
                let mut m = StationModel2D::alcu_tab();
                m.advance_for_s(800.0, v, 0.02);
                show(&m, &format!("800 W {v} mm/s"));
            }
        }
        "thin" => {
            for (top, bot) in [(450.0, 300.0), (200.0, 150.0), (100.0, 100.0)] {
                for p in [800.0, 1600.0, 3000.0] {
                    let mut m =
                        StationModel2D::new(multiphysics::Station2DConfig::alcu_joint(top, bot));
                    m.advance_for_s(p, 175.0, 0.02);
                    show(&m, &format!("{top}/{bot} um {p} W"));
                }
            }
        }
        "step" => {
            let mut m = StationModel2D::alcu_tab();
            m.advance_for_s(1600.0, 175.0, 0.02);
            show(&m, "1600 W settled");
            m.advance_for_s(400.0, 175.0, 0.002);
            show(&m, "dropped to 400 W, 2ms");
            m.advance_for_s(400.0, 175.0, 0.02);
            show(&m, "dropped to 400 W, 20ms");
            let prof = m.temperature_profile_c(13);
            println!(
                "axis  {:?}",
                prof.iter().map(|v| format!("{v:.0}")).collect::<Vec<_>>()
            );
            let prof = m.radial_profile_c(0.0, 13);
            println!(
                "radial {:?}",
                prof.iter().map(|v| format!("{v:.0}")).collect::<Vec<_>>()
            );
        }
        "profile" => {
            for (top, bot, p) in [
                (450.0, 300.0, 3000.0),
                (100.0, 100.0, 3000.0),
                (100.0, 100.0, 6000.0),
            ] {
                let mut m =
                    StationModel2D::new(multiphysics::Station2DConfig::alcu_joint(top, bot));
                m.advance_for_s(p, 175.0, 0.02);
                show(&m, &format!("{top}/{bot} {p} W"));
                let prof = m.temperature_profile_c(33);
                println!(
                    "axis {:?}",
                    prof.iter().map(|v| format!("{v:.0}")).collect::<Vec<_>>()
                );
            }
        }
        "blow" => {
            for (top, bot) in [(450.0, 300.0), (200.0, 150.0), (100.0, 100.0), (50.0, 50.0)] {
                for p in [2000.0, 3000.0, 4000.0, 6000.0] {
                    let mut m =
                        StationModel2D::new(multiphysics::Station2DConfig::alcu_joint(top, bot));
                    m.advance_for_s(p, 175.0, 0.02);
                    show(&m, &format!("{top}/{bot} um {p} W"));
                }
            }
        }
        "mara" => {
            for p in [650.0, 1200.0, 2400.0] {
                for on in [true, false] {
                    let sources = sim::Sources::load();
                    let mut cfg = multiphysics::Station2DConfig::alcu_tab(sources);
                    if !on {
                        cfg.marangoni_gradient_n_mk = 0.0;
                    }
                    let mut m = StationModel2D::new(cfg);
                    m.advance_for_s(p, 175.0, 0.02);
                    show(&m, &format!("{p} W marangoni={on}"));
                }
            }
        }
        _ => println!("modes: power speed thin step profile blow mara"),
    }
}
