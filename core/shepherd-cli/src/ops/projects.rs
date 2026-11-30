use clap::Subcommand;
use shepherd_client::{ListGoalsQuery, ListProjectsQuery};
use uuid::Uuid;

use super::args::{Body, Guarded, Keyed, Page};
use crate::context::{Context, Reply};
use crate::exit::Failure;

#[derive(Subcommand, Debug)]
pub enum ProjectOps {
    /// List projects.
    #[command(name = "listProjects")]
    ListProjects {
        #[command(flatten)]
        page: Page,
        #[arg(long)]
        include_archived: Option<bool>,
    },
    /// Create a project.
    #[command(name = "createProject")]
    CreateProject {
        #[command(flatten)]
        body: Body,
        #[command(flatten)]
        keyed: Keyed,
    },
    /// Show a project.
    #[command(name = "getProject")]
    GetProject {
        #[arg(long)]
        project_id: Uuid,
    },
    /// Edit a project's text or default settings.
    #[command(name = "updateProject")]
    UpdateProject {
        #[arg(long)]
        project_id: Uuid,
        #[command(flatten)]
        body: Body,
        #[command(flatten)]
        guarded: Guarded,
    },
    /// Archive a project.
    #[command(name = "archiveProject")]
    ArchiveProject {
        #[arg(long)]
        project_id: Uuid,
        #[command(flatten)]
        body: Body,
        #[command(flatten)]
        guarded: Guarded,
    },
    /// List a project's goals.
    #[command(name = "listGoals")]
    ListGoals {
        #[arg(long)]
        project_id: Uuid,
        #[command(flatten)]
        page: Page,
        #[arg(long)]
        include_archived: Option<bool>,
    },
    /// Create a goal.
    #[command(name = "createGoal")]
    CreateGoal {
        #[arg(long)]
        project_id: Uuid,
        #[command(flatten)]
        body: Body,
        #[command(flatten)]
        keyed: Keyed,
    },
    /// Show a goal.
    #[command(name = "getGoal")]
    GetGoal {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long)]
        goal_id: Uuid,
    },
    /// Edit a goal's title or description.
    #[command(name = "updateGoal")]
    UpdateGoal {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long)]
        goal_id: Uuid,
        #[command(flatten)]
        body: Body,
        #[command(flatten)]
        guarded: Guarded,
    },
    /// Archive a goal.
    #[command(name = "archiveGoal")]
    ArchiveGoal {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long)]
        goal_id: Uuid,
        #[command(flatten)]
        body: Body,
        #[command(flatten)]
        guarded: Guarded,
    },
    /// Show a goal's epic dependency graph.
    #[command(name = "getGoalGraph")]
    GetGoalGraph {
        #[arg(long)]
        project_id: Uuid,
        #[arg(long)]
        goal_id: Uuid,
    },
}

impl ProjectOps {
    pub async fn run(self, cx: &mut Context) -> Result<Reply, Failure> {
        let client = &cx.client;
        match self {
            Self::ListProjects {
                page,
                include_archived,
            } => Reply::of(
                client
                    .list_projects(&ListProjectsQuery {
                        cursor: page.cursor,
                        limit: page.limit,
                        include_archived,
                    })
                    .await?,
            ),
            Self::CreateProject { body, keyed } => {
                Reply::of(client.create_project(&body.read()?, &keyed.opts()).await?)
            }
            Self::GetProject { project_id } => Reply::of(client.get_project(project_id).await?),
            Self::UpdateProject {
                project_id,
                body,
                guarded,
            } => Reply::of(
                client
                    .update_project(project_id, &body.read()?, &guarded.opts())
                    .await?,
            ),
            Self::ArchiveProject {
                project_id,
                body,
                guarded,
            } => Reply::of(
                client
                    .archive_project(project_id, &body.read()?, &guarded.opts())
                    .await?,
            ),
            Self::ListGoals {
                project_id,
                page,
                include_archived,
            } => Reply::of(
                client
                    .list_goals(
                        project_id,
                        &ListGoalsQuery {
                            cursor: page.cursor,
                            limit: page.limit,
                            include_archived,
                        },
                    )
                    .await?,
            ),
            Self::CreateGoal {
                project_id,
                body,
                keyed,
            } => Reply::of(
                client
                    .create_goal(project_id, &body.read()?, &keyed.opts())
                    .await?,
            ),
            Self::GetGoal {
                project_id,
                goal_id,
            } => Reply::of(client.get_goal(project_id, goal_id).await?),
            Self::UpdateGoal {
                project_id,
                goal_id,
                body,
                guarded,
            } => Reply::of(
                client
                    .update_goal(project_id, goal_id, &body.read()?, &guarded.opts())
                    .await?,
            ),
            Self::ArchiveGoal {
                project_id,
                goal_id,
                body,
                guarded,
            } => Reply::of(
                client
                    .archive_goal(project_id, goal_id, &body.read()?, &guarded.opts())
                    .await?,
            ),
            Self::GetGoalGraph {
                project_id,
                goal_id,
            } => Reply::of(client.get_goal_graph(project_id, goal_id).await?),
        }
    }
}
