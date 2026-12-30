// Thin bindings for OCCT's C++ value types and overloaded functions.
#pragma once
#include <BRepBndLib.hxx>
#include <BRepCheck_Analyzer.hxx>
#include <BRepGProp.hxx>
#include <GProp_GProps.hxx>
#include <IntCurvesFace_ShapeIntersector.hxx>
#include <STEPControl_Reader.hxx>
#include <StepData_StepModel.hxx>
#include <TopExp_Explorer.hxx>
#include <gp_Lin.hxx>
#include <array>
#include <memory>
#include <stdexcept>

using Shape = TopoDS_Shape;
using Solids = TopExp_Explorer;
using Ray = IntCurvesFace_ShapeIntersector;

inline std::unique_ptr<Shape> read_step(const std::string &path, const std::string &label) {
    STEPControl_Reader reader;
    if (reader.ReadFile(path.c_str()) != IFSelect_RetDone)
        throw std::runtime_error("cannot read STEP");
    if (label.empty()) {
        if (!reader.TransferRoots()) throw std::runtime_error("no STEP roots");
    } else {
        int id = reader.StepModel()->NextNumberForLabel(label.c_str());
        if (!id || !reader.TransferOne(id)) throw std::runtime_error("missing STEP entity");
    }
    return std::make_unique<Shape>(reader.OneShape());
}
inline bool valid(const Shape &s) {
    return !s.IsNull() && BRepCheck_Analyzer(s).IsValid();
}
inline std::unique_ptr<Solids> solids(const Shape &s) {
    return std::make_unique<Solids>(s, TopAbs_SOLID);
}
inline std::array<double, 11> properties(const Shape &s, bool gauss, double eps) {
    Bnd_Box box;
    BRepBndLib::AddOptimal(s, box);
    const auto lo = box.CornerMin(), hi = box.CornerMax();
    GProp_GProps props;
    const auto err = gauss ? BRepGProp::VolumeProperties(s, props, eps)
        : BRepGProp::VolumePropertiesGK(s, props, eps, false, true, true);
    const auto c = props.CentreOfMass();
    return {lo.X(),lo.Y(),lo.Z(),hi.X(),hi.Y(),hi.Z(),props.Mass(),c.X(),c.Y(),c.Z(),err};
}
inline std::unique_ptr<Ray> intersector(const Shape &s, double tol) {
    auto ray = std::make_unique<Ray>();
    ray->Load(s, tol);
    return ray;
}
inline void cast_down(Ray &ray, double x, double y, double z, double length) {
    ray.Perform(gp_Lin(gp_Pnt(x,y,z), gp_Dir(0,0,-1)), 0, length);
    if (!ray.IsDone()) throw std::runtime_error("STEP intersection failed");
}
inline double height(const Ray &ray, int index) {
    return ray.Pnt(index).Z();
}
