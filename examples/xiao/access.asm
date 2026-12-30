acl 1 module mechanics assembly "Check access through the USB-C opening" {
  param shift = 0 mm in -4..4 mm
  use plug = part("plug.acl", shift: shift)
  use tray = part("tray.acl", shift: shift)
  joint insertion = fixed(world, plug.origin, same_way: true)
  joint seating = fixed(world, tray.origin, same_way: true)
  check clearance(plug, tray) >= 0.3 mm
  check no_collisions()
}
