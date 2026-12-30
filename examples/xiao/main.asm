acl 1 module mechanics assembly "XIAO carrier and tray" {
  param shift = 0 mm in -4..4 mm
  use pcb = board("carrier.acl", shift: shift)
  use tray = part("tray.acl", shift: shift)
  joint mounting = fixed(world, pcb.mount, same_way: true)
  joint seating = fixed(world, tray.origin, same_way: true)
  check clearance(pcb, tray) >= 0.45 mm
  check no_collisions()
}
