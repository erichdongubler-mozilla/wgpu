use wgpu::util::DeviceExt as _;
use wgpu_test::{apply, gpu_test, GpuTestConfiguration, TestParameters, TestingContext};

pub fn all_tests(vec: &mut Vec<wgpu_test::GpuTestInitializer>) {
    vec.push(TRUSTED_WITHOUT_PRESERVE_NON_FINITE_FLOATS);
}

/// A shader module created without `preserve_non_finite_floats` compiles and runs on every backend.
#[apply(gpu_test!)]
static TRUSTED_WITHOUT_PRESERVE_NON_FINITE_FLOATS: GpuTestConfiguration =
    GpuTestConfiguration::new()
        .parameters(
            TestParameters::default()
                .downlevel_flags(wgpu::DownlevelFlags::COMPUTE_SHADERS)
                .limits(wgpu::Limits::downlevel_defaults()),
        )
        .run_async(trusted_without_preserve_non_finite_floats);

async fn trusted_without_preserve_non_finite_floats(ctx: TestingContext) {
    const COUNT: u32 = 64;

    // SAFETY: The shader performs no floating-point operations.
    let module = unsafe {
        ctx.device.create_shader_module_trusted(
            wgpu::ShaderModuleDescriptor {
                label: None,
                source: wgpu::ShaderSource::Wgsl(
                    "
                    @group(0) @binding(0)
                    var<storage, read_write> out: array<u32>;

                    @compute @workgroup_size(64)
                    fn main(@builtin(global_invocation_id) g: vec3<u32>) {
                        out[g.x] = g.x * 2u;
                    }
                    "
                    .into(),
                ),
            },
            wgpu::ShaderRuntimeChecks {
                preserve_non_finite_floats: false,
                ..wgpu::ShaderRuntimeChecks::checked()
            },
        )
    };

    let pipeline = ctx
        .device
        .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: None,
            layout: None,
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });

    let out_buffer = ctx
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::cast_slice(&[0_u32; COUNT as usize]),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        });
    let readback = ctx.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(COUNT) * 4,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });

    let bind_group = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: out_buffer.as_entire_binding(),
        }],
    });

    let mut encoder = ctx.device.create_command_encoder(&Default::default());
    {
        let mut compute_pass = encoder.begin_compute_pass(&Default::default());
        compute_pass.set_pipeline(&pipeline);
        compute_pass.set_bind_group(0, &bind_group, &[]);
        compute_pass.dispatch_workgroups(1, 1, 1);
    }
    encoder.copy_buffer_to_buffer(&out_buffer, 0, &readback, 0, u64::from(COUNT) * 4);
    ctx.queue.submit(Some(encoder.finish()));

    readback.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    ctx.async_poll(wgpu::PollType::wait_indefinitely())
        .await
        .unwrap();

    let view = readback.slice(..).get_mapped_range().unwrap();
    let out: &[u32] = bytemuck::cast_slice(&view);
    let expected: Vec<u32> = (0..COUNT).map(|i| i * 2).collect();
    assert_eq!(out, expected.as_slice());
}
