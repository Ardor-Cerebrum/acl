acl 1
module mechanics
assembly "Adjustable carriage" {
  use base = part("body.acl")
  use slider = part("shuttle.part")
  let z0 = base.seat_z
  frame mount = place(origin: [0,0,z0], z: [0,0,1], x: [1,0,0])
  joint attach = fixed(world, base.origin, same_way: true)
  joint lift = prismatic(mount, slider.origin, same_way: true, limit: 0..30 mm, at: 0 mm)
  pose raised = [lift: 20 mm]
  check clearance(base, slider) >= 0.75 mm
  check no_collisions()
}
